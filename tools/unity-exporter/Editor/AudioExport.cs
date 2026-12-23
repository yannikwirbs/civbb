// AudioSource components and the clips they and the play audio behaviour use, as X_audio (ADR 0162). Unity decodes
// every clip, whatever its file is; the export carries 16-bit WAV files and the compiler encodes them.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using UnityEditor;
using UnityEngine;
using static Civbb.Exporter.Json;

namespace Civbb.Exporter
{
    sealed class AudioExport
    {
        /// Longest clip exported, in seconds: the compiler's cap on all clips together.
        const float Longest = 600;

        /// Points a custom rolloff curve is sampled at, closer together near the source.
        const int RolloffPoints = 33;

        static readonly string[] Platforms = { "Standalone", "Android", "iOS" };

        readonly Transform root;
        readonly Func<byte[], int> view;
        readonly Action<string> skip;
        readonly List<string> clips = new List<string>(), sources = new List<string>();
        readonly Dictionary<AudioClip, int> clipIndex = new Dictionary<AudioClip, int>();
        readonly Dictionary<Transform, int> sourceIndex = new Dictionary<Transform, int>();
        int silent = -1;

        /// `node` gives a transform's glTF node, `view` stores bytes and gives their buffer view, `skip` counts what is
        /// left out.
        public AudioExport(Transform root, Func<Transform, int> node, Func<byte[], int> view, Action<string> skip)
        {
            (this.root, this.view, this.skip) = (root, view, skip);
            foreach (var s in root.GetComponentsInChildren<AudioSource>(true))
            {
                if (!s.enabled || s.mute)
                {
                    skip(s.mute ? "AudioSource (muted)" : "AudioSource (disabled)");
                    continue;
                }
                if (!sourceIndex.ContainsKey(s.transform))
                {
                    sourceIndex[s.transform] = sources.Count;
                }
                sources.Add(Source(s, node(s.transform)));
            }
        }

        public string Report() => $"{sources.Count} audio sources, {clips.Count} audio clips";

        /// `X_audio`, or null without sources.
        public string Extension() => sources.Count == 0 ? null
            : $"{{\"clips\":[{string.Join(",", clips)}],\"sources\":[{string.Join(",", sources)}]}}";

        /// The first source on the object at `path` below the avatar root, or -1.
        public int SourceAt(string path)
        {
            var t = string.IsNullOrEmpty(path) ? root : root.Find(path);
            return t != null && sourceIndex.TryGetValue(t, out int i) ? i : -1;
        }

        string Source(AudioSource s, int node)
        {
            var clip = s.clip != null ? $"\"clip\":{Clip(s.clip)}," : "";
            float min = Mathf.Max(s.minDistance, 0);
            return $"{{\"node\":{node},{clip}\"play_on_active\":{Bool(s.playOnAwake)},\"looping\":{Bool(s.loop)}," +
                $"\"volume\":{Num(Mathf.Clamp01(s.volume))},\"pitch\":{Num(Mathf.Clamp(s.pitch, -3, 3))}," +
                $"\"spatial_blend\":{Num(Mathf.Clamp01(s.spatialBlend))},\"rolloff\":{Rolloff(s)}," +
                $"\"min_distance\":{Num(min)},\"max_distance\":{Num(Mathf.Max(s.maxDistance, min))}," +
                $"\"doppler\":{Num(Mathf.Clamp(s.dopplerLevel, 0, 5))}}}";
        }

        static string Rolloff(AudioSource s)
        {
            switch (s.rolloffMode)
            {
                case AudioRolloffMode.Logarithmic: return "{\"type\":\"logarithmic\"}";
                case AudioRolloffMode.Linear: return "{\"type\":\"linear\"}";
            }
            // Its time is the distance as a part of the maximum.
            var curve = s.GetCustomCurve(AudioSourceCurveType.CustomRolloff);
            var points = Enumerable.Range(0, RolloffPoints).Select(i =>
            {
                float t = (float)(i * i) / ((RolloffPoints - 1) * (RolloffPoints - 1));
                return Nums(t, Mathf.Clamp01(curve.Evaluate(t)));
            });
            return $"{{\"type\":\"curve\",\"points\":[{string.Join(",", points)}]}}";
        }

        /// A clip's index, written if new. A missing or unreadable clip is an empty one, so that lists keep their
        /// positions.
        public int Clip(AudioClip clip)
        {
            if (clip != null && clipIndex.TryGetValue(clip, out int found))
            {
                return found;
            }
            var wav = clip != null && clip.length <= Longest ? Read(clip) : null;
            if (wav == null)
            {
                skip(clip == null ? "audio clip (missing)" : clip.length > Longest ? "audio clip (over 10 minutes)"
                    : "audio clip (unreadable)");
                if (silent < 0)
                {
                    silent = Add("(none)", Wav(new float[0], 1, 48000));
                }
                if (clip != null)
                {
                    clipIndex[clip] = silent;
                }
                return silent;
            }
            return clipIndex[clip] = Add(clip.name, wav);
        }

        int Add(string name, byte[] wav)
        {
            clips.Add($"{{\"name\":{Str(name)},\"buffer_view\":{view(wav)},\"mime_type\":\"audio/wav\"}}");
            return clips.Count - 1;
        }

        /// A clip's samples as its source file has them: reimported uncompressed at the file's own rate, read, then its
        /// import settings restored. Null when Unity cannot read it.
        static byte[] Read(AudioClip clip)
        {
            var path = AssetDatabase.GetAssetPath(clip);
            var importer = AssetImporter.GetAtPath(path) as AudioImporter;
            if (importer == null)
            {
                return Samples(clip);
            }
            var settings = importer.defaultSampleSettings;
            bool background = importer.loadInBackground;
            var overrides = Platforms.Where(importer.ContainsSampleSettingsOverride)
                .ToDictionary(p => p, importer.GetOverrideSampleSettings);
            var plain = settings;
            plain.loadType = AudioClipLoadType.DecompressOnLoad;
            plain.compressionFormat = AudioCompressionFormat.PCM;
            plain.sampleRateSetting = AudioSampleRateSetting.PreserveSampleRate;
            importer.defaultSampleSettings = plain;
            importer.loadInBackground = false;
            foreach (var p in overrides.Keys)
            {
                importer.ClearSampleSettingOverride(p);
            }
            importer.SaveAndReimport();
            try
            {
                return Samples(AssetDatabase.LoadAssetAtPath<AudioClip>(path));
            }
            finally
            {
                importer.defaultSampleSettings = settings;
                importer.loadInBackground = background;
                foreach (var p in overrides)
                {
                    importer.SetOverrideSampleSettings(p.Key, p.Value);
                }
                importer.SaveAndReimport();
            }
        }

        static byte[] Samples(AudioClip clip)
        {
            var samples = new float[clip.samples * clip.channels];
            return clip.LoadAudioData() && clip.GetData(samples, 0) ? Wav(samples, clip.channels, clip.frequency) : null;
        }

        static byte[] Wav(float[] samples, int channels, int rate)
        {
            using var stream = new MemoryStream();
            using var w = new BinaryWriter(stream);
            int bytes = samples.Length * 2;
            w.Write(Encoding.ASCII.GetBytes("RIFF"));
            w.Write(36 + bytes);
            w.Write(Encoding.ASCII.GetBytes("WAVEfmt "));
            w.Write(16);
            w.Write((short)1);
            w.Write((short)channels);
            w.Write(rate);
            w.Write(rate * channels * 2);
            w.Write((short)(channels * 2));
            w.Write((short)16);
            w.Write(Encoding.ASCII.GetBytes("data"));
            w.Write(bytes);
            foreach (float s in samples)
            {
                w.Write((short)Mathf.Clamp(Mathf.RoundToInt(s * 32768), -32768, 32767));
            }
            w.Flush();
            return stream.ToArray();
        }
    }
}
