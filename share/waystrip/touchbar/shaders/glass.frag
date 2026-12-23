#version 440
// See components/Glass.qml. Compile with scripts/build-shaders.sh.
layout(location = 0) in vec2 local;
layout(location = 1) in vec2 behind;
layout(location = 0) out vec4 color;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 size;      // of the glass
    vec4 radii;     // top left, top right, bottom right, bottom left
    vec4 tint;      // premultiplied, as Qt passes colors
    vec2 bar;       // size of the whole bar
    vec2 sheet;     // size of the image with all frames
    vec2 origin;    // of the frame shown, in the image
    float strength; // of the clip, 0 to 1
};
layout(binding = 1) uniform sampler2D frames;

// Blurring greys colors out; this makes up for it.
const float SATURATION = 1.3;

// A Gaussian over 30 px each way, from every sixth pixel. Past an edge of the
// frame it repeats that edge, rather than show the frame above or below.
vec3 blurred(vec2 p) {
    vec3 sum = vec3(0.0);
    float weights = 0.0;
    for (int y = -5; y <= 5; y++) {
        for (int x = -5; x <= 5; x++) {
            vec2 d = 6.0 * vec2(float(x), float(y));
            float weight = exp(-dot(d, d) / 450.0);
            vec2 at = clamp(p + d, vec2(0.5), bar - 0.5);
            sum += weight * texture(frames, (origin + at) / sheet).rgb;
            weights += weight;
        }
    }
    return sum / weights;
}

void main() {
    // Distance to the edge of the rounded rectangle, negative inside.
    vec2 p = local - size / 2.0;
    float r = p.x < 0.0 ? (p.y < 0.0 ? radii.x : radii.w) : (p.y < 0.0 ? radii.y : radii.z);
    vec2 q = abs(p) - size / 2.0 + r;
    float edge = min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
    float cover = clamp(0.5 - edge, 0.0, 1.0);

    vec3 clip = blurred(behind);
    float gray = dot(clip, vec3(0.2126, 0.7152, 0.0722));
    clip = clamp(mix(vec3(gray), clip, SATURATION), 0.0, 1.0);
    color = vec4(tint.rgb + clip * strength * (1.0 - tint.a), 1.0) * cover * qt_Opacity;
}
