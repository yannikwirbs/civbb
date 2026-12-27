// UI (ADR 0117): triangles in pixels pulled by address, placed by a matrix per view (the window, or a panel in the
// world: ADR 0130) from the set the vertex names (ADR 0131), in plain colour or times a texture of the bindless array.
// Compiled by `cargo xtask shaders`.

static const uint NONE = 0xffffffff;

// `Vertex` in `overlay.rs`: 48 bytes.
struct Vertex
{
    float2 pos;   // pixels, origin top left
    float2 uv;
    float4 color; // linear, straight alpha
    uint texture; // bindless index or NONE
    uint space;   // matrix set
    float depth;  // off the plane along the matrix's third column, in pixels (ADR 0145)
    float level;  // the finest mip level sampled; 0: as usual (ADR 0257)
};

struct Matrix
{
    float4 columns[4]; // pixels to clip space
};

struct Push
{
    Matrix* matrices; // sets of one per view of a multiview pass
    Vertex* vertices;
    uint views;
};

[[vk::push_constant]] Push pc;

[[vk::binding(0, 0)]] Sampler2D textures[];

struct Varyings
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD;
    float4 color : COLOR;
    nointerpolation uint texture : TEXTURE;
    nointerpolation float level : LEVEL;
};

[shader("vertex")]
Varyings vertex(uint index: SV_VulkanVertexID, uint view: SV_ViewID)
{
    Vertex v = pc.vertices[index];
    Matrix m = pc.matrices[v.space * pc.views + view];
    Varyings o;
    o.position = m.columns[0] * v.pos.x + m.columns[1] * v.pos.y + m.columns[2] * v.depth + m.columns[3];
    o.uv = v.uv;
    o.color = v.color;
    o.texture = v.texture;
    o.level = v.level;
    return o;
}

[shader("fragment")]
float4 fragment(Varyings i) : SV_Target
{
    float4 c = i.color;
    if (i.texture != NONE)
    {
        uint slot = NonUniformResourceIndex(i.texture);
        if (i.level > 0.0)
            c *= textures[slot].SampleLevel(i.uv, max(i.level, textures[slot].CalculateLevelOfDetail(i.uv)));
        else
            c *= textures[slot].Sample(i.uv);
    }
    return c;
}
