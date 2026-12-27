// A mirror's surface in the forward pass (ADR 0174): a rectangle showing the image of what is before it, drawn earlier
// in the frame from the eye's place behind the mirror. Compiled by `cargo xtask shaders`.

// As in `mesh.slang`.
struct View
{
    float4 view_proj[4]; // columns
    float4 eye;   // w: the time, unused here
    float4 light_dir;
    float4 light_color;
    float4 ambient;
};

struct Push
{
    View* view; // one record per view of a multiview pass
    float2 texel; // one over the target's size in pixels
    float4 center;
    float4 right; // from the centre to the edges
    float4 up;
};

[[vk::push_constant]] Push pc;

[[vk::binding(0, 0)]] Sampler2DArray image; // one layer per view

struct Varyings
{
    float4 position : SV_Position;
    nointerpolation uint view : VIEW;
};

// Two counter-clockwise triangles seen from the front.
[shader("vertex")]
Varyings vertex(uint index: SV_VulkanVertexID, uint view: SV_ViewID)
{
    static const float2 corners[6] = { float2(-1, -1), float2(1, -1), float2(1, 1), float2(-1, -1), float2(1, 1), float2(-1, 1) };
    float2 c = corners[index];
    float3 p = pc.center.xyz + pc.right.xyz * c.x + pc.up.xyz * c.y;
    View v = pc.view[view];
    Varyings o;
    o.position = v.view_proj[0] * p.x + v.view_proj[1] * p.y + v.view_proj[2] * p.z + v.view_proj[3];
    o.view = view;
    return o;
}

// The image is the whole view as seen from behind the mirror: the same pixel, left and right swapped.
[shader("fragment")]
float4 fragment(Varyings i) : SV_Target
{
    float2 uv = i.position.xy * pc.texel;
    return float4(image.SampleLevel(float3(1 - uv.x, uv.y, i.view), 0).rgb, 1);
}
