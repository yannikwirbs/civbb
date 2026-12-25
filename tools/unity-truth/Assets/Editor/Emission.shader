// Shows the `[HDR]` emission colour as the shader gets it, alpha included (`Emission.cs`).
Shader "Hidden/CIVBB/Emission"
{
    Properties { [HDR] _EmissionColor ("Emission", Color) = (1, 1, 1, 1) }
    SubShader
    {
        Pass
        {
            CGPROGRAM
            #pragma vertex vert
            #pragma fragment frag
            #include "UnityCG.cginc"
            float4 _EmissionColor;
            float4 vert(float4 v : POSITION) : SV_POSITION { return UnityObjectToClipPos(v); }
            float4 frag() : SV_Target { return _EmissionColor; }
            ENDCG
        }
    }
}
