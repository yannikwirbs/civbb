// The view effects (ADR 0253): one triangle over the whole target that reads the scene's image and changes what the
// eyes see of it. All sizes are tangents of angles off the eye's axis, so both eyes of a headset get the same effect in
// the same direction. Compiled by `cargo xtask shaders`.

struct Push
{
    float4 tangents[2]; // per view: left, right, up, down
    float hue;          // turns
    float grey;
    float wobble;
    float waves;
    float phase;
    float blur;
    float blocks;
    float edges;
};

[[vk::push_constant]] Push pc;

[[vk::binding(0, 0)]] Sampler2DArray image; // one layer per view

static const float TAU = 6.28318530718;
static const int TAPS = 16;
// The edges' darkness starts and is full at these tangents off the axis.
static const float EDGE_INNER = 0.25;
static const float EDGE_OUTER = 1.0;

struct Varyings
{
    float4 position : SV_Position;
    float2 uv : UV;
    nointerpolation uint view : VIEW;
};

[shader("vertex")]
Varyings vertex(uint index: SV_VulkanVertexID, uint view: SV_ViewID)
{
    float2 uv = float2((index << 1) & 2, index & 2);
    Varyings o;
    o.position = float4(uv * 2 - 1, 0, 1);
    o.uv = uv;
    o.view = view;
    return o;
}

// The scene in a direction (x to the right, y up).
float4 look(float2 dir, float4 t, uint view)
{
    float2 uv = (dir - t.xz) / (t.yw - t.xz);
    return image.SampleLevel(float3(uv, view), 0);
}

[shader("fragment")]
float4 fragment(Varyings i) : SV_Target
{
    float4 t = pc.tangents[i.view];
    float2 straight = lerp(t.xz, t.yw, i.uv);
    float2 dir = straight;
    if (pc.blocks > 0)
        dir = (floor(dir / pc.blocks) + 0.5) * pc.blocks;
    // Each axis waves along the other; together they shift by `wobble` at most.
    dir += pc.wobble * 0.70710678 * sin(TAU * (pc.waves * dir.yx + pc.phase));
    float4 c;
    if (pc.blur > 0)
    {
        // Taps spread evenly over the disc, turned by the golden angle.
        c = 0;
        for (int k = 0; k < TAPS; k++)
        {
            float a = 2.39996323 * k;
            c += look(dir + pc.blur * sqrt((k + 0.5) / TAPS) * float2(cos(a), sin(a)), t, i.view);
        }
        c /= TAPS;
    }
    else
        c = look(dir, t, i.view);
    float3 rgb = c.rgb;
    if (pc.hue != 0)
    {
        // A turn about the grey axis.
        float3 k = 0.57735027;
        float a = TAU * pc.hue;
        rgb = max(rgb * cos(a) + cross(k, rgb) * sin(a) + k * dot(k, rgb) * (1 - cos(a)), 0);
    }
    rgb = lerp(rgb, dot(rgb, float3(0.2126, 0.7152, 0.0722)).xxx, pc.grey);
    rgb *= 1 - pc.edges * smoothstep(EDGE_INNER, EDGE_OUTER, length(straight));
    return float4(rgb, c.a);
}
