#version 440
// See components/RoundedImage.qml. Compile with scripts/build-shaders.sh.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 color;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 size;
    vec4 radii;     // top left, top right, bottom right, bottom left
    vec2 part;
};
layout(binding = 1) uniform sampler2D source;

void main() {
    // Distance to the edge of the rounded rectangle, negative inside.
    vec2 p = (qt_TexCoord0 - 0.5) * size;
    float r = p.x < 0.0 ? (p.y < 0.0 ? radii.x : radii.w) : (p.y < 0.0 ? radii.y : radii.z);
    vec2 q = abs(p) - size / 2.0 + r;
    float edge = min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
    color = texture(source, (qt_TexCoord0 - 0.5) * part + 0.5) * clamp(0.5 - edge, 0.0, 1.0) * qt_Opacity;
}
