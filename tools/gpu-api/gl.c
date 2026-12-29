#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <epoxy/gl.h>
#include <epoxy/egl.h>
#include <drm_fourcc.h>
#include <gbm.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

#include "shaders.h"

// One host thread owns the EGL context and all its unshared GL objects.
static int device_fd = -1;
static struct gbm_device *gbm;
static EGLDisplay display;
static EGLContext context;
static GLuint textures[4];
static GLsync pending;
static GLuint timer;
static int w, h;

static int fail(const char *message)
{
    fprintf(stderr, "OpenGL: %s\n", message);
    return -1;
}

static int egl_failure(const char *op)
{
    fprintf(stderr, "%s failed: EGL error %#x\n", op, eglGetError());
    return -1;
}

static int check_gl(const char *op)
{
    GLenum error = glGetError();
    if (error == GL_NO_ERROR)
        return 0;
    fprintf(stderr, "%s failed: GL error %#x\n", op, error);
    return -1;
}

static int start_context(const char *node)
{
    device_fd = open(node, O_RDWR | O_CLOEXEC);
    if (device_fd < 0) {
        perror(node);
        return -1;
    }
    gbm = gbm_create_device(device_fd);
    if (!gbm)
        return fail("gbm_create_device failed");
    if (!epoxy_has_egl_extension(EGL_NO_DISPLAY, "EGL_EXT_platform_base") ||
        !epoxy_has_egl_extension(EGL_NO_DISPLAY, "EGL_KHR_platform_gbm"))
        return fail("EGL_EXT_platform_base and EGL_KHR_platform_gbm required");

    display = eglGetPlatformDisplayEXT(EGL_PLATFORM_GBM_KHR, gbm, NULL);
    if (!display)
        return egl_failure("eglGetPlatformDisplayEXT");
    EGLint major, minor;
    if (!eglInitialize(display, &major, &minor))
        return egl_failure("eglInitialize");
    if (major < 1 || (major == 1 && minor < 5))
        return fail("EGL 1.5 required for surfaceless rendering and EGLImage");
    if (!epoxy_has_egl_extension(display, "EGL_EXT_image_dma_buf_import") ||
        !epoxy_has_egl_extension(display, "EGL_EXT_image_dma_buf_import_modifiers"))
        return fail("EGL DMA-BUF import with explicit modifiers required");
    if (!eglBindAPI(EGL_OPENGL_API))
        return egl_failure("eglBindAPI");

    const EGLint attrs[] = {
        EGL_SURFACE_TYPE, 0, EGL_RENDERABLE_TYPE, EGL_OPENGL_BIT, EGL_NONE
    };
    EGLConfig config;
    EGLint count;
    if (!eglChooseConfig(display, attrs, &config, 1, &count))
        return egl_failure("eglChooseConfig");
    if (count != 1)
        return fail("no desktop GL config on GBM device");
    const EGLint profile[] = {
        EGL_CONTEXT_MAJOR_VERSION, 4, EGL_CONTEXT_MINOR_VERSION, 5,
        EGL_CONTEXT_OPENGL_PROFILE_MASK, EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT, EGL_NONE
    };
    context = eglCreateContext(display, config, EGL_NO_CONTEXT, profile);
    if (!context)
        return egl_failure("eglCreateContext");
    if (!eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, context))
        return egl_failure("eglMakeCurrent");
    const char *gpu = (const char *)glGetString(GL_RENDERER);
    fprintf(stderr, "OpenGL: %s on %s, EGL %d.%d, %s, GL %s\n",
            node, gbm_device_get_backend_name(gbm), major, minor, gpu, glGetString(GL_VERSION));
    if (!strstr(gpu, "NVIDIA") || !strstr(gpu, "4070 SUPER"))
        return fail("expected NVIDIA RTX 4070 SUPER");
    if (!epoxy_is_desktop_gl() || epoxy_gl_version() < 45)
        return fail("desktop OpenGL 4.5 or newer required");
    if (!epoxy_has_gl_extension("GL_EXT_EGL_image_storage"))
        return fail("GL_EXT_EGL_image_storage required");
    return check_gl("context initialization");
}

static int import_texture(int index, int fd)
{
    const uint64_t modifier = DRM_FORMAT_MOD_NVIDIA_BLOCK_LINEAR_2D(0, 1, 2, 6, 0);
    const EGLAttrib attrs[] = {
        EGL_WIDTH, w, EGL_HEIGHT, h,
        EGL_LINUX_DRM_FOURCC_EXT, DRM_FORMAT_ARGB8888,
        EGL_DMA_BUF_PLANE0_FD_EXT, fd,
        EGL_DMA_BUF_PLANE0_OFFSET_EXT, 0,
        EGL_DMA_BUF_PLANE0_PITCH_EXT, w * 4,
        EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT, (uint32_t)modifier,
        EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT, modifier >> 32,
        EGL_IMAGE_PRESERVED, EGL_TRUE, EGL_NONE
    };
    EGLImage image = eglCreateImage(display, EGL_NO_CONTEXT, EGL_LINUX_DMA_BUF_EXT, NULL, attrs);
    if (!image) {
        fprintf(stderr, "OpenGL: buffer %d, ARGB8888 block linear, %dx%d\n", index, w, h);
        return egl_failure("eglCreateImage");
    }
    GLuint texture = textures[index];
    glEGLImageTargetTextureStorageEXT(texture, image, NULL);
    // The GL texture retains the imported storage. The host owns the fd.
    if (!eglDestroyImage(display, image))
        return egl_failure("eglDestroyImage");
    if (check_gl("glEGLImageTargetTextureStorageEXT") < 0)
        return -1;
    glTextureParameteri(texture, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    glTextureParameteri(texture, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    return check_gl("texture parameters");
}

static int create_pipeline(void)
{
    GLuint program = glCreateProgram();
    const GLenum stages[] = { GL_VERTEX_SHADER, GL_FRAGMENT_SHADER };
    const char *sources[] = { vertex_source, fragment_source };
    GLint ok;
    char log[4096] = {0};
    for (int i = 0; i < 2; i++) {
        GLuint shader = glCreateShader(stages[i]);
        if (check_gl("shader creation") < 0)
            return -1;
        glShaderSource(shader, 1, &sources[i], NULL);
        glCompileShader(shader);
        glGetShaderiv(shader, GL_COMPILE_STATUS, &ok);
        if (!ok) {
            glGetShaderInfoLog(shader, sizeof log, NULL, log);
            fprintf(stderr, "%s shader compilation failed: %s\n", i ? "fragment" : "vertex", log);
            return -1;
        }
        glAttachShader(program, shader);
        glDeleteShader(shader);
    }
    glLinkProgram(program);
    glGetProgramiv(program, GL_LINK_STATUS, &ok);
    if (!ok) {
        glGetProgramInfoLog(program, sizeof log, NULL, log);
        fprintf(stderr, "GL link failed: %s\n", log);
        return -1;
    }
    glUseProgram(program);

    GLuint vao, fbo;
    glCreateVertexArrays(1, &vao);
    glBindVertexArray(vao);
    glCreateFramebuffers(1, &fbo);
    glNamedFramebufferTexture(fbo, GL_COLOR_ATTACHMENT0, textures[3], 0);
    GLenum status = glCheckNamedFramebufferStatus(fbo, GL_FRAMEBUFFER);
    if (status != GL_FRAMEBUFFER_COMPLETE) {
        fprintf(stderr, "OpenGL: ARGB8888 block linear FBO incomplete: %#x\n", status);
        return -1;
    }
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glBindTextureUnit(1, textures[2]);
    glDisable(GL_DITHER);
    glDisable(GL_FRAMEBUFFER_SRGB);
    glDisable(GL_BLEND);
    glViewport(0, 0, w, h);
    glEnable(GL_SCISSOR_TEST);
    return check_gl("pipeline setup");
}

void teardown(void)
{
    if (context) {
        if (!eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT))
            egl_failure("eglMakeCurrent (release)");
        if (!eglDestroyContext(display, context))
            egl_failure("eglDestroyContext");
        context = EGL_NO_CONTEXT;
        pending = NULL;
        timer = 0;
    }
    if (display && !eglTerminate(display))
        egl_failure("eglTerminate");
    display = EGL_NO_DISPLAY;
    if (gbm)
        gbm_device_destroy(gbm);
    gbm = NULL;
    if (device_fd >= 0 && close(device_fd) < 0)
        perror("close render node");
    device_fd = -1;
}

int setup(const char *node, int width, int height, const int fds[4], int profile, int rerecord)
{
    if (rerecord || context || !node || !fds || width <= 0 || width > INT_MAX / 4 || height < 32)
        return fail("invalid setup arguments or context already initialized");
    w = width;
    h = height;
    if (start_context(node) < 0)
        goto error;
    if (profile) glGenQueries(1, &timer);
    glCreateTextures(GL_TEXTURE_2D, 4, textures);
    if (check_gl("glCreateTextures") < 0)
        goto error;
    for (int i = 0; i < 4; i++)
        if (import_texture(i, fds[i]) < 0)
            goto error;
    if (create_pipeline() < 0)
        goto error;
    return 0;

error:
    teardown();
    return -1;
}

int submit(int which, int strip)
{
    if (!context || pending || (unsigned)which > 1 || (unsigned)strip > 1)
        return fail("invalid submit or previous frame still pending");
    glBindTextureUnit(0, textures[which]);
    glScissor(0, strip ? h / 2 - 16 : 0, w, strip ? 32 : h);
    if (timer) glBeginQuery(GL_TIME_ELAPSED, timer);
    glDrawArrays(GL_TRIANGLES, 0, 3);
    if (timer) glEndQuery(GL_TIME_ELAPSED);
    pending = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
    glFlush();
    if (check_gl("frame submission") < 0)
        return -1;
    return pending ? 0 : fail("glFenceSync returned NULL");
}

int wait_done(void)
{
    if (!pending)
        return fail("no frame pending");
    GLenum result = glClientWaitSync(pending, 0, 2000000000ULL);
    if (result == GL_TIMEOUT_EXPIRED)
        return fail("GPU wait timed out after 2 seconds");
    if (result != GL_ALREADY_SIGNALED && result != GL_CONDITION_SATISFIED) {
        fprintf(stderr, "glClientWaitSync returned %#x, GL error %#x\n", result, glGetError());
        return -1;
    }
    glDeleteSync(pending);
    pending = NULL;
    return check_gl("frame completion");
}

// Producer process only. Neither call participates in the timed loop.
int upload(int index, const void *pixels)
{
    glTextureSubImage2D(textures[index], 0, 0, 0, w, h, GL_BGRA, GL_UNSIGNED_BYTE, pixels);
    glFinish();
    return check_gl("upload");
}

int download(int index, void *pixels)
{
    glGetTextureImage(textures[index], 0, GL_BGRA, GL_UNSIGNED_BYTE, w * h * 4, pixels);
    return check_gl("download");
}

int64_t gpu_ns(void)
{
    GLuint64 elapsed;
    glGetQueryObjectui64v(timer, GL_QUERY_RESULT, &elapsed);
    if (check_gl("GPU timer")) return -1;
    return elapsed;
}
