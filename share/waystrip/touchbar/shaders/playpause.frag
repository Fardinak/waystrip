#version 440
// See components/PlayPauseIcon.qml. Compile with scripts/build-shaders.sh.
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 color;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float playing;  // 0: the triangle of play.svg, 1: the bars of pause.svg
    float unit;     // pixels in one of the 24 units of the icons
};

// Signed distance to a convex shape with four corners, clockwise.
float quad(vec2 p, vec2 a, vec2 b, vec2 c, vec2 d) {
    vec2 v[4] = vec2[4](a, b, c, d);
    float near = 1e6;
    bool inside = true;
    for (int i = 0; i < 4; i++) {
        vec2 from = v[i], side = v[(i + 1) % 4] - from, to = p - from;
        float along = clamp(dot(to, side) / max(dot(side, side), 1e-6), 0.0, 1.0);
        near = min(near, length(to - side * along));
        if (side.x * to.y - side.y * to.x < 0.0)
            inside = false;
    }
    return inside ? -near : near;
}

void main() {
    vec2 p = qt_TexCoord0 * 24.0;
    // The triangle in two halves, each of which becomes a bar. The bars are
    // lines; `round` gives them, and the triangle's corners, their thickness.
    float left = quad(p, mix(vec2(7.5, 6.0), vec2(8.5, 7.0), playing), mix(vec2(12.5, 9.0), vec2(8.501, 7.0), playing),
                      mix(vec2(12.5, 15.0), vec2(8.501, 17.0), playing), mix(vec2(7.5, 18.0), vec2(8.5, 17.0), playing));
    float right = quad(p, mix(vec2(12.5, 9.0), vec2(15.5, 7.0), playing), mix(vec2(17.5, 12.0), vec2(15.501, 7.0), playing),
                       mix(vec2(17.5, 12.0), vec2(15.501, 17.0), playing), mix(vec2(12.5, 15.0), vec2(15.5, 17.0), playing));
    float round = mix(0.6, 1.5, playing);
    float edge = (min(left, right) - round) * unit;
    color = vec4(clamp(0.5 - edge, 0.0, 1.0)) * qt_Opacity;
}
