#!/bin/sh
# Compiles the bar's shaders. Run it after changing one and commit the results,
# so that installing the bar doesn't need qsb (qt6-shadertools).
set -e
cd "$(dirname "$0")/../share/waystrip/touchbar/shaders"
for shader in *.vert *.frag; do
    "${QSB:-/usr/lib/qt6/bin/qsb}" --glsl "100 es,120,150" -o "$shader.qsb" "$shader"
done
