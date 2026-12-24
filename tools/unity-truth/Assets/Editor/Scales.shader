// Shows a surface's world normal and the side seen, or its tangent and the sign of its winding (`Scales.cs`).
Shader "Hidden/CIVBB/Scales"
{
    Properties { _Mode ("Mode", Float) = 0 }
    SubShader
    {
        Pass
        {
            Cull Off
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #pragma target 3.0
            #include "UnityCG.cginc"
            float _Mode;
            struct v2f { float4 pos : SV_POSITION; float3 n : TEXCOORD0; float3 t : TEXCOORD1; };
            v2f vert(appdata_tan v)
            {
                v2f o;
                o.pos = UnityObjectToClipPos(v.vertex);
                o.n = UnityObjectToWorldNormal(v.normal);
                o.t = UnityObjectToWorldDir(v.tangent.xyz);
                return o;
            }
            float4 frag(v2f i, float side : VFACE) : SV_Target
            {
                return _Mode < 0.5 ? float4(i.n, side > 0 ? 1 : -1) : float4(i.t, unity_WorldTransformParams.w);
            }
            ENDCG
        }
    }
}
