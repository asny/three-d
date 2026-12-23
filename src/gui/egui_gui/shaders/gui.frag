uniform sampler2D image;

in vec2 uvs;
in vec4 col;

layout (location = 0) out vec4 outColor;

// Dithering based on interleaved gradient noise, see https://blog.demofox.org/2022/01/01/interleaved-gradient-noise-a-different-kind-of-low-discrepancy-sequence/
float dither(vec2 p)
{
    float noise = fract(52.9829189 * fract(0.06711056 * p.x + 0.00583715 * p.y));
    return 0.95 * (noise - 0.5) / 255.0;
}

void main()
{
    // The colors are sRGB and multiplied with alpha, and are also expected to be blended as sRGB.
    outColor = col * texture(image, uvs);
    outColor.rgb += dither(gl_FragCoord.xy);
}
