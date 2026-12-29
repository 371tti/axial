#version 450 core
void main() {
#ifdef VULKAN
    int id = gl_VertexIndex;
#else
    int id = gl_VertexID;
#endif
    gl_Position = vec4(ivec2((id << 1) & 2, id & 2) * 2 - 1, 0, 1);
}
