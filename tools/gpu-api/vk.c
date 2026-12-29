// Single-threaded, one Vulkan context per worker. The host owns the four DMA-BUFs.
#define _POSIX_C_SOURCE 200809L
#include <fcntl.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <unistd.h>
#include <libdrm/drm_fourcc.h>
#include <vulkan/vulkan.h>
#include "spirv.h"

#define FAIL(...) do { fprintf(stderr, "vk: " __VA_ARGS__); fputc('\n', stderr); return -1; } while (0)
#define CHECK(expr) do { VkResult r_ = (expr); if (r_ != VK_SUCCESS) \
    FAIL("%s returned %d", #expr, r_); } while (0)
#define CREATE(fn, parent, info, dst) do { VkResult r_ = fn(parent, &(info), NULL, &(dst)); \
    if (r_ != VK_SUCCESS) { (dst) = VK_NULL_HANDLE; FAIL("%s returned %d", #fn, r_); } } while (0)

static const VkFormat format = VK_FORMAT_B8G8R8A8_UNORM;
static const VkExternalMemoryHandleTypeFlagBits dma_buf = VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT;
static const VkImageSubresourceRange color = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};

enum { BG0, BG1, FG, DST, N_IMAGES };
struct image {
    VkImage handle;
    VkImageView view;
    VkDeviceMemory memory;
};
static struct context {
    VkInstance instance;
    VkPhysicalDevice gpu;
    VkDevice device;
    uint32_t family;
    VkQueue queue;
    PFN_vkGetMemoryFdPropertiesKHR fd_properties;
    VkExtent2D size;
    struct image images[N_IMAGES];
    VkSampler sampler;
    VkDescriptorSetLayout set_layout;
    VkDescriptorPool descriptors;
    VkDescriptorSet sets[2];
    VkShaderModule shaders[2];
    VkPipelineLayout layout;
    VkPipeline pipeline;
    VkCommandPool pool;
    VkCommandBuffer commands[4]; // index = 2 * strip + background
    VkFence fence;
    bool pending, profile, rerecord;
    VkQueryPool timer;
    float period;
} ctx;

static int open_device(const char *node) {
    struct stat st;
    if (stat(node, &st) < 0) { perror(node); return -1; }
    if (!S_ISCHR(st.st_mode)) FAIL("%s is not a device", node);
    if (setenv("VK_DRIVER_FILES", "/usr/share/vulkan/icd.d/nvidia_icd.json", 1)) {
        perror("VK_DRIVER_FILES");
        return -1;
    }
    VkApplicationInfo app = {
        .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_3,
    };
    VkInstanceCreateInfo instance = {
        .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &app,
    };
    VkResult result = vkCreateInstance(&instance, NULL, &ctx.instance);
    if (result != VK_SUCCESS) { ctx.instance = VK_NULL_HANDLE; FAIL("vkCreateInstance returned %d", result); }
    uint32_t count;
    CHECK(vkEnumeratePhysicalDevices(ctx.instance, &count, NULL));
    if (!count) FAIL("no Vulkan devices");
    VkPhysicalDevice devices[count];
    CHECK(vkEnumeratePhysicalDevices(ctx.instance, &count, devices));
    for (uint32_t i = 0; i < count; ++i) {
        VkPhysicalDeviceDrmPropertiesEXT drm = {
            .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DRM_PROPERTIES_EXT,
        };
        VkPhysicalDeviceProperties2 props = {
            .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2, .pNext = &drm,
        };
        vkGetPhysicalDeviceProperties2(devices[i], &props);
        if (!(drm.hasRender && makedev(drm.renderMajor, drm.renderMinor) == st.st_rdev) &&
            !(drm.hasPrimary && makedev(drm.primaryMajor, drm.primaryMinor) == st.st_rdev))
            continue;
        if (props.properties.apiVersion < VK_API_VERSION_1_3 ||
            props.properties.vendorID != 0x10de ||
            strcmp(props.properties.deviceName, "NVIDIA GeForce RTX 4070 SUPER"))
            FAIL("unexpected device at %s: %s", node, props.properties.deviceName);
        ctx.period = props.properties.limits.timestampPeriod;
        ctx.gpu = devices[i];
        break;
    }
    if (!ctx.gpu) FAIL("no Vulkan device for %s", node);
    vkGetPhysicalDeviceQueueFamilyProperties(ctx.gpu, &count, NULL);
    VkQueueFamilyProperties families[count];
    vkGetPhysicalDeviceQueueFamilyProperties(ctx.gpu, &count, families);
    for (ctx.family = 0; ctx.family < count; ++ctx.family)
        if (families[ctx.family].queueFlags & VK_QUEUE_GRAPHICS_BIT) break;
    if (ctx.family == count) FAIL("no graphics queue");
    if (ctx.profile && families[ctx.family].timestampValidBits != 64) FAIL("expected 64-bit timestamps");
    float priority = 1;
    VkDeviceQueueCreateInfo queue = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueFamilyIndex = ctx.family,
        .queueCount = 1, .pQueuePriorities = &priority,
    };
    const char *extensions[] = {
        VK_EXT_PHYSICAL_DEVICE_DRM_EXTENSION_NAME, VK_KHR_EXTERNAL_MEMORY_FD_EXTENSION_NAME,
        VK_EXT_EXTERNAL_MEMORY_DMA_BUF_EXTENSION_NAME, VK_EXT_IMAGE_DRM_FORMAT_MODIFIER_EXTENSION_NAME,
        VK_EXT_QUEUE_FAMILY_FOREIGN_EXTENSION_NAME,
    };
    VkPhysicalDeviceVulkan13Features features = {
        .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES,
        .dynamicRendering = VK_TRUE, .synchronization2 = VK_TRUE,
    };
    VkDeviceCreateInfo device = {
        .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .pNext = &features,
        .queueCreateInfoCount = 1, .pQueueCreateInfos = &queue,
        .enabledExtensionCount = sizeof extensions / sizeof *extensions, .ppEnabledExtensionNames = extensions,
    };
    CREATE(vkCreateDevice, ctx.gpu, device, ctx.device);
    vkGetDeviceQueue(ctx.device, ctx.family, 0, &ctx.queue);
    ctx.fd_properties = (PFN_vkGetMemoryFdPropertiesKHR)vkGetDeviceProcAddr(ctx.device, "vkGetMemoryFdPropertiesKHR");
    if (!ctx.fd_properties) FAIL("missing vkGetMemoryFdPropertiesKHR");
    return 0;
}

static int check_usage(VkImageUsageFlags usage) {
    VkPhysicalDeviceExternalImageFormatInfo external = {
        .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_IMAGE_FORMAT_INFO, .handleType = dma_buf,
    };
    VkPhysicalDeviceImageDrmFormatModifierInfoEXT modifier = {
        .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_DRM_FORMAT_MODIFIER_INFO_EXT, .pNext = &external,
        .drmFormatModifier = DRM_FORMAT_MOD_NVIDIA_BLOCK_LINEAR_2D(0, 1, 2, 6, 0), .sharingMode = VK_SHARING_MODE_EXCLUSIVE,
    };
    VkPhysicalDeviceImageFormatInfo2 info = {
        .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_FORMAT_INFO_2, .pNext = &modifier,
        .format = format, .type = VK_IMAGE_TYPE_2D, .tiling = VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT,
        .usage = usage,
    };
    VkExternalImageFormatProperties ext = {.sType = VK_STRUCTURE_TYPE_EXTERNAL_IMAGE_FORMAT_PROPERTIES};
    VkImageFormatProperties2 props = {.sType = VK_STRUCTURE_TYPE_IMAGE_FORMAT_PROPERTIES_2, .pNext = &ext};
    VkResult r = vkGetPhysicalDeviceImageFormatProperties2(ctx.gpu, &info, &props);
    if (r != VK_SUCCESS || !(ext.externalMemoryProperties.externalMemoryFeatures & VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT) ||
        !(ext.externalMemoryProperties.compatibleHandleTypes & dma_buf) ||
        props.imageFormatProperties.maxExtent.width < ctx.size.width ||
        props.imageFormatProperties.maxExtent.height < ctx.size.height)
        FAIL("block linear BGRA DMA-BUF usage %#x unsupported at %ux%u (VkResult %d)",
             usage, ctx.size.width, ctx.size.height, r);
    return 0;
}

static int import_image(struct image *image, int fd, VkImageUsageFlags usage) {
    struct stat st;
    if (fstat(fd, &st) < 0) { perror("DMA-BUF fstat"); return -1; }
    VkSubresourceLayout plane = {.rowPitch = (VkDeviceSize)ctx.size.width * 4};
    VkImageDrmFormatModifierExplicitCreateInfoEXT modifier = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_DRM_FORMAT_MODIFIER_EXPLICIT_CREATE_INFO_EXT,
        .drmFormatModifier = DRM_FORMAT_MOD_NVIDIA_BLOCK_LINEAR_2D(0, 1, 2, 6, 0), .drmFormatModifierPlaneCount = 1, .pPlaneLayouts = &plane,
    };
    VkExternalMemoryImageCreateInfo external = {
        .sType = VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_IMAGE_CREATE_INFO, .pNext = &modifier, .handleTypes = dma_buf,
    };
    VkImageCreateInfo info = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO, .pNext = &external,
        .imageType = VK_IMAGE_TYPE_2D, .format = format, .extent = {ctx.size.width, ctx.size.height, 1},
        .mipLevels = 1, .arrayLayers = 1, .samples = VK_SAMPLE_COUNT_1_BIT,
        .tiling = VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT, .usage = usage,
        .sharingMode = VK_SHARING_MODE_EXCLUSIVE, .initialLayout = VK_IMAGE_LAYOUT_UNDEFINED,
    };
    CREATE(vkCreateImage, ctx.device, info, image->handle);
    VkMemoryRequirements req;
    vkGetImageMemoryRequirements(ctx.device, image->handle, &req);
    VkImageSubresource sub = {.aspectMask = VK_IMAGE_ASPECT_MEMORY_PLANE_0_BIT_EXT};
    VkSubresourceLayout actual;
    vkGetImageSubresourceLayout(ctx.device, image->handle, &sub, &actual);
    if (st.st_size <= 0 || (VkDeviceSize)st.st_size < req.size || req.size < plane.rowPitch * ctx.size.height ||
        actual.offset || actual.rowPitch != plane.rowPitch || actual.size > req.size)
        FAIL("incompatible DMA-BUF fd %d: bytes=%ld required=%lu offset=%lu pitch=%lu plane=%lu",
             fd, st.st_size, req.size, actual.offset, actual.rowPitch, actual.size);
    VkMemoryFdPropertiesKHR props = {.sType = VK_STRUCTURE_TYPE_MEMORY_FD_PROPERTIES_KHR};
    CHECK(ctx.fd_properties(ctx.device, dma_buf, fd, &props));
    uint32_t types = props.memoryTypeBits & req.memoryTypeBits;
    if (!types) FAIL("no compatible memory type for fd %d", fd);
    VkMemoryDedicatedAllocateInfo dedicated = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO, .image = image->handle,
    };
    VkImportMemoryFdInfoKHR import = {
        .sType = VK_STRUCTURE_TYPE_IMPORT_MEMORY_FD_INFO_KHR, .pNext = &dedicated, .handleType = dma_buf,
        .fd = fcntl(fd, F_DUPFD_CLOEXEC, 0),
    };
    if (import.fd < 0) { perror("DMA-BUF dup"); return -1; }
    VkMemoryAllocateInfo allocate = {
        .sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, .pNext = &import,
        .allocationSize = req.size, .memoryTypeIndex = __builtin_ctz(types),
    };
    VkResult r = vkAllocateMemory(ctx.device, &allocate, NULL, &image->memory);
    if (r != VK_SUCCESS) {
        close(import.fd); // On success the Vulkan implementation owns this duplicate.
        image->memory = VK_NULL_HANDLE;
        FAIL("vkAllocateMemory fd %d returned %d", fd, r);
    }
    CHECK(vkBindImageMemory(ctx.device, image->handle, image->memory, 0));
    VkImageViewCreateInfo view = {
        .sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO, .image = image->handle,
        .viewType = VK_IMAGE_VIEW_TYPE_2D, .format = format, .subresourceRange = color,
    };
    CREATE(vkCreateImageView, ctx.device, view, image->view);
    return 0;
}

static int create_descriptors(void) {
    VkSamplerCreateInfo sampler = {
        .sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO, .magFilter = VK_FILTER_NEAREST,
        .minFilter = VK_FILTER_NEAREST, .mipmapMode = VK_SAMPLER_MIPMAP_MODE_NEAREST,
    };
    CREATE(vkCreateSampler, ctx.device, sampler, ctx.sampler);
    VkDescriptorType type = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    VkDescriptorSetLayoutBinding bindings[2];
    for (uint32_t i = 0; i < 2; ++i)
        bindings[i] = (VkDescriptorSetLayoutBinding){
            .binding = i, .descriptorType = type, .descriptorCount = 1, .stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT,
        };
    VkDescriptorSetLayoutCreateInfo layout = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, .bindingCount = 2, .pBindings = bindings,
    };
    CREATE(vkCreateDescriptorSetLayout, ctx.device, layout, ctx.set_layout);
    VkDescriptorPoolSize size = {type, 4};
    VkDescriptorPoolCreateInfo pool = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO, .maxSets = 2, .poolSizeCount = 1, .pPoolSizes = &size,
    };
    CREATE(vkCreateDescriptorPool, ctx.device, pool, ctx.descriptors);
    VkDescriptorSetLayout layouts[] = {ctx.set_layout, ctx.set_layout};
    VkDescriptorSetAllocateInfo sets = {
        .sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO, .descriptorPool = ctx.descriptors,
        .descriptorSetCount = 2, .pSetLayouts = layouts,
    };
    CHECK(vkAllocateDescriptorSets(ctx.device, &sets, ctx.sets));
    for (int bg = 0; bg < 2; ++bg) {
        for (uint32_t binding = 0; binding < 2; ++binding) {
            VkDescriptorImageInfo image = {
                .sampler = ctx.sampler, .imageView = ctx.images[binding ? FG : bg].view,
                .imageLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            };
            VkWriteDescriptorSet write = {
                .sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET, .dstSet = ctx.sets[bg], .dstBinding = binding,
                .descriptorCount = 1, .descriptorType = type, .pImageInfo = &image,
            };
            vkUpdateDescriptorSets(ctx.device, 1, &write, 0, NULL);
        }
    }
    return 0;
}

static int create_pipeline(void) {
    VkPipelineLayoutCreateInfo layout = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO, .setLayoutCount = 1, .pSetLayouts = &ctx.set_layout,
    };
    CREATE(vkCreatePipelineLayout, ctx.device, layout, ctx.layout);
    VkPipelineShaderStageCreateInfo stages[2];
    for (int i = 0; i < 2; ++i) {
        VkShaderModuleCreateInfo module = {
            .sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
            .codeSize = i ? sizeof fragment_spv : sizeof vertex_spv, .pCode = i ? fragment_spv : vertex_spv,
        };
        CREATE(vkCreateShaderModule, ctx.device, module, ctx.shaders[i]);
        stages[i] = (VkPipelineShaderStageCreateInfo){
            .sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, .module = ctx.shaders[i],
            .stage = i ? VK_SHADER_STAGE_FRAGMENT_BIT : VK_SHADER_STAGE_VERTEX_BIT, .pName = "main",
        };
    }
    VkPipelineVertexInputStateCreateInfo vertex = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO,
    };
    VkPipelineInputAssemblyStateCreateInfo assembly = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO, .topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST,
    };
    VkViewport full = {.width = ctx.size.width, .height = ctx.size.height, .maxDepth = 1};
    VkPipelineViewportStateCreateInfo viewport = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO, .viewportCount = 1,
        .pViewports = &full, .scissorCount = 1,
    };
    VkDynamicState scissor = VK_DYNAMIC_STATE_SCISSOR;
    VkPipelineDynamicStateCreateInfo dynamic = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO, .dynamicStateCount = 1, .pDynamicStates = &scissor,
    };
    VkPipelineRasterizationStateCreateInfo raster = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO, .polygonMode = VK_POLYGON_MODE_FILL,
        .cullMode = VK_CULL_MODE_NONE, .lineWidth = 1,
    };
    VkPipelineMultisampleStateCreateInfo samples = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO, .rasterizationSamples = VK_SAMPLE_COUNT_1_BIT,
    };
    VkPipelineColorBlendAttachmentState output = {.colorWriteMask = 0xf};
    VkPipelineColorBlendStateCreateInfo blend = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO, .attachmentCount = 1, .pAttachments = &output,
    };
    VkPipelineRenderingCreateInfo rendering = {
        .sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO, .colorAttachmentCount = 1, .pColorAttachmentFormats = &format,
    };
    VkGraphicsPipelineCreateInfo pipeline = {
        .sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO, .pNext = &rendering,
        .stageCount = 2, .pStages = stages, .pVertexInputState = &vertex, .pInputAssemblyState = &assembly,
        .pViewportState = &viewport, .pRasterizationState = &raster, .pMultisampleState = &samples,
        .pColorBlendState = &blend, .pDynamicState = &dynamic, .layout = ctx.layout,
    };
    CHECK(vkCreateGraphicsPipelines(ctx.device, VK_NULL_HANDLE, 1, &pipeline, NULL, &ctx.pipeline));
    return 0;
}

// Each job borrows exactly two inputs and the output, all in GENERAL at both host boundaries.
static void transfer(VkCommandBuffer cmd, int bg, bool acquire) {
    int indices[] = {bg, FG, DST};
    VkImageMemoryBarrier2 barriers[3];
    for (int i = 0; i < 3; ++i) {
        bool dst = indices[i] == DST;
        VkImageLayout layout = dst ? VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL : VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        VkPipelineStageFlags2 stage = dst ? VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT :
                                            VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT;
        VkAccessFlags2 access = dst ? VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT :
                                      VK_ACCESS_2_SHADER_SAMPLED_READ_BIT;
        barriers[i] = (VkImageMemoryBarrier2){
            .sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER_2,
            .srcStageMask = acquire ? VK_PIPELINE_STAGE_2_NONE : stage,
            .srcAccessMask = acquire ? VK_ACCESS_2_NONE : access,
            .dstStageMask = acquire ? stage : VK_PIPELINE_STAGE_2_NONE,
            .dstAccessMask = acquire ? access : VK_ACCESS_2_NONE,
            .oldLayout = acquire ? VK_IMAGE_LAYOUT_GENERAL : layout,
            .newLayout = acquire ? layout : VK_IMAGE_LAYOUT_GENERAL,
            .srcQueueFamilyIndex = acquire ? VK_QUEUE_FAMILY_FOREIGN_EXT : ctx.family,
            .dstQueueFamilyIndex = acquire ? ctx.family : VK_QUEUE_FAMILY_FOREIGN_EXT,
            .image = ctx.images[indices[i]].handle, .subresourceRange = color,
        };
    }
    VkDependencyInfo info = {
        .sType = VK_STRUCTURE_TYPE_DEPENDENCY_INFO, .imageMemoryBarrierCount = 3, .pImageMemoryBarriers = barriers,
    };
    vkCmdPipelineBarrier2(cmd, &info);
}

static int record(int bg, int strip) {
    VkCommandBuffer cmd = ctx.commands[2 * strip + bg];
    VkCommandBufferBeginInfo begin = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO, .flags = VK_COMMAND_BUFFER_USAGE_SIMULTANEOUS_USE_BIT,
    };
    CHECK(vkBeginCommandBuffer(cmd, &begin));
    if (ctx.timer) vkCmdResetQueryPool(cmd, ctx.timer, 0, 2);
    transfer(cmd, bg, true);
    if (ctx.timer) vkCmdWriteTimestamp2(cmd, VK_PIPELINE_STAGE_2_TOP_OF_PIPE_BIT, ctx.timer, 0);
    VkRect2D area = {.extent = ctx.size};
    if (strip) {
        area.offset.y = ctx.size.height / 2 - 16;
        area.extent.height = 32;
    }
    VkRenderingAttachmentInfo attachment = {
        .sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO, .imageView = ctx.images[DST].view,
        .imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        .loadOp = strip ? VK_ATTACHMENT_LOAD_OP_LOAD : VK_ATTACHMENT_LOAD_OP_DONT_CARE,
        .storeOp = VK_ATTACHMENT_STORE_OP_STORE,
    };
    VkRenderingInfo rendering = {
        .sType = VK_STRUCTURE_TYPE_RENDERING_INFO, .renderArea = area, .layerCount = 1,
        .colorAttachmentCount = 1, .pColorAttachments = &attachment,
    };
    vkCmdBeginRendering(cmd, &rendering);
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, ctx.pipeline);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, ctx.layout, 0, 1, &ctx.sets[bg], 0, NULL);
    vkCmdSetScissor(cmd, 0, 1, &area);
    vkCmdDraw(cmd, 3, 1, 0, 0);
    vkCmdEndRendering(cmd);
    if (ctx.timer) vkCmdWriteTimestamp2(cmd, VK_PIPELINE_STAGE_2_BOTTOM_OF_PIPE_BIT, ctx.timer, 1);
    transfer(cmd, bg, false);
    CHECK(vkEndCommandBuffer(cmd));
    return 0;
}

static int create_resources(const int fds[4]) {
    if (check_usage(VK_IMAGE_USAGE_SAMPLED_BIT) || check_usage(VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT))
        return -1;
    for (int i = 0; i < N_IMAGES; ++i) {
        VkImageUsageFlags usage = i == DST ? VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT : VK_IMAGE_USAGE_SAMPLED_BIT;
        if (import_image(&ctx.images[i], fds[i], usage)) return -1;
    }
    if (create_descriptors() || create_pipeline()) return -1;
    if (ctx.profile) {
        VkQueryPoolCreateInfo query = {
            .sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO, .queryType = VK_QUERY_TYPE_TIMESTAMP, .queryCount = 2,
        };
        CREATE(vkCreateQueryPool, ctx.device, query, ctx.timer);
    }
    VkCommandPoolCreateInfo pool = {
        .flags = ctx.rerecord ? VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT : 0,
        .sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO, .queueFamilyIndex = ctx.family,
    };
    CREATE(vkCreateCommandPool, ctx.device, pool, ctx.pool);
    VkCommandBufferAllocateInfo commands = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, .commandPool = ctx.pool,
        .level = VK_COMMAND_BUFFER_LEVEL_PRIMARY, .commandBufferCount = 4,
    };
    CHECK(vkAllocateCommandBuffers(ctx.device, &commands, ctx.commands));
    if (!ctx.rerecord) {
        for (int strip = 0; strip < 2; ++strip)
            for (int bg = 0; bg < 2; ++bg)
                if (record(bg, strip)) return -1;
    }
    VkFenceCreateInfo fence = {.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
    CREATE(vkCreateFence, ctx.device, fence, ctx.fence);
    return 0;
}

int submit(int which, int strip) {
    if (!ctx.fence || ctx.pending || (unsigned)which > 1 || (unsigned)strip > 1)
        FAIL("invalid submission or previous job still pending");
    if (ctx.rerecord && record(which, strip)) return -1; // vkBeginCommandBuffer resets a completed buffer.
    VkCommandBufferSubmitInfo command = {
        .sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_SUBMIT_INFO, .commandBuffer = ctx.commands[2 * strip + which],
    };
    VkSubmitInfo2 job = {
        .sType = VK_STRUCTURE_TYPE_SUBMIT_INFO_2, .commandBufferInfoCount = 1, .pCommandBufferInfos = &command,
    };
    CHECK(vkResetFences(ctx.device, 1, &ctx.fence));
    CHECK(vkQueueSubmit2(ctx.queue, 1, &job, ctx.fence));
    ctx.pending = true;
    return 0;
}

int wait_done(void) {
    if (!ctx.pending) FAIL("no pending submission");
    CHECK(vkWaitForFences(ctx.device, 1, &ctx.fence, VK_TRUE, 2000000000ULL));
    ctx.pending = false;
    return 0;
}

void teardown(void) {
    VkDevice d = ctx.device;
    if (ctx.pending && wait_done()) return; // Do not release in-use images after a timeout.
    if (d) {
        vkDestroyFence(d, ctx.fence, NULL);
        vkDestroyCommandPool(d, ctx.pool, NULL);
        vkDestroyQueryPool(d, ctx.timer, NULL);
        vkDestroyPipeline(d, ctx.pipeline, NULL);
        for (int i = 0; i < 2; ++i) vkDestroyShaderModule(d, ctx.shaders[i], NULL);
        vkDestroyPipelineLayout(d, ctx.layout, NULL);
        vkDestroyDescriptorPool(d, ctx.descriptors, NULL);
        vkDestroyDescriptorSetLayout(d, ctx.set_layout, NULL);
        vkDestroySampler(d, ctx.sampler, NULL);
        for (int i = 0; i < N_IMAGES; ++i) {
            vkDestroyImageView(d, ctx.images[i].view, NULL);
            vkDestroyImage(d, ctx.images[i].handle, NULL);
            vkFreeMemory(d, ctx.images[i].memory, NULL);
        }
        vkDestroyDevice(d, NULL);
    }
    if (ctx.instance) vkDestroyInstance(ctx.instance, NULL);
    ctx = (struct context){0};
}

int setup(const char *node, int width, int height, const int fds[4], int profile, int rerecord) {
    ctx.profile = profile;
    ctx.rerecord = rerecord;
    if (ctx.instance || !node || width <= 0 || height < 32 || !fds)
        FAIL("invalid setup or context already active");
    ctx.size = (VkExtent2D){width, height};
    if (open_device(node) || create_resources(fds)) {
        teardown();
        return -1;
    }
    return 0;
}

int64_t gpu_ns(void) {
    uint64_t times[2];
    CHECK(vkGetQueryPoolResults(ctx.device, ctx.timer, 0, 2, sizeof times, times, sizeof(uint64_t), VK_QUERY_RESULT_64_BIT));
    if (times[1] <= times[0]) FAIL("non-increasing GPU timestamps");
    return (times[1] - times[0]) * (double)ctx.period;
}
