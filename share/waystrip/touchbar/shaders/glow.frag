#version 440
// See components/Glow.qml. Compile with scripts/build-shaders.sh.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 color;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float amount;   // how bright, 0 to 1
    float reach;    // how far the light gets, in pixels
    vec2 size;
    vec2 at;        // where it comes from
    vec4 radii;     // top left, top right, bottom right, bottom left
};

void main() {
    // Distance to the edge of the rounded rectangle, negative inside.
    vec2 p = (qt_TexCoord0 - 0.5) * size;
    float r = p.x < 0.0 ? (p.y < 0.0 ? radii.x : radii.w) : (p.y < 0.0 ? radii.y : radii.z);
    vec2 q = abs(p) - size / 2.0 + r;
    float edge = min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;

    float d = length(qt_TexCoord0 * size - at) / reach;
    float light = amount * exp(-d * d);
    color = vec4(light) * clamp(0.5 - edge, 0.0, 1.0) * qt_Opacity;
}
