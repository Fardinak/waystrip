#version 440
// See components/Glass.qml. Compile with scripts/build-shaders.sh.
layout(location = 0) in vec4 qt_Vertex;
layout(location = 1) in vec2 qt_MultiTexCoord0;
layout(location = 0) out vec2 local;
layout(location = 1) out vec2 behind;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 size;
    vec4 radii;
    vec4 tint;
    vec2 bar;
    vec2 sheet;
    vec2 origin;
    float strength;
};

void main() {
    gl_Position = qt_Matrix * qt_Vertex;
    local = qt_MultiTexCoord0 * size;
    // Where this is on the bar, in pixels. With OpenGL, the only backend the
    // bar uses, y points up.
    behind = vec2(gl_Position.x + 1.0, 1.0 - gl_Position.y) / 2.0 * bar;
}
