// Writes a copy of a .unitypackage whose references to VRChat's script classes point to our stand-ins (ADR 0258), so
// that a project without the SDK reads the components. The classes are found by Unity's public rule for the fileID of a
// class in a DLL, whatever DLL guid the package names. The SDK's own assets that the package refers to are added to it
// (`SdkAssets`, ADR 0259).
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Text;
using System.Text.RegularExpressions;
using Civbb.Exporter.StandIns;
using UnityEditor;
using UnityEngine;

namespace Civbb.Exporter
{
    public static class StandInPackage
    {
        /// The largest text asset that is rewritten; its text takes twice that in memory.
        const long MaxText = 512L << 20;

        /// A reference to a class in a DLL. Unity breaks long flow mappings over lines after a comma.
        static readonly Regex Script = new Regex(@"\{fileID:\s+(-?\d+),\s+guid:\s+[0-9a-fA-F]{32},\s+type:\s+3\}", RegexOptions.CultureInvariant);

        static readonly Regex Reference = new Regex(@"guid:\s+([0-9a-f]{32})", RegexOptions.CultureInvariant);

        /// Whether the project has the SDK, so that its own classes read the components.
        public static bool HasSdk()
        {
            foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
            {
                if (assembly.GetType("VRC.SDK3.Avatars.Components.VRCAvatarDescriptor") != null)
                {
                    return true;
                }
            }
            return false;
        }

        /// Writes the copy into the project's `Temp`, which Unity empties when it exits, and gives its path.
        public static string Rewrite(string path)
        {
            var guids = Guids();
            var copy = Path.GetFullPath(FileUtil.GetUniqueTempPathInProject() + ".unitypackage");
            int references = 0, added = 0;
            var own = new HashSet<string>();
            var needed = new SortedSet<string>(StringComparer.Ordinal);
            // A tree refers to clips in turn.
            void Want(string text)
            {
                foreach (Match m in Reference.Matches(text))
                {
                    var guid = m.Groups[1].Value;
                    if (SdkAssets.Knows(guid) && needed.Add(guid))
                    {
                        Want(SdkAssets.Asset(guid).text);
                    }
                }
            }
            using (var from = new GZipStream(File.OpenRead(path), CompressionMode.Decompress))
            using (var to = new GZipStream(File.Create(copy), System.IO.Compression.CompressionLevel.Fastest))
            {
                var header = new byte[512];
                while (UnityPackage.ReadFull(from, header, 512) && !Array.TrueForAll(header, b => b == 0))
                {
                    long size = UnityPackage.Octal(header, 124, 12), padded = (size + 511) / 512 * 512;
                    var type = (char)header[156];
                    var start = new byte[Math.Min(padded, 512)];
                    if (size < 0 || !UnityPackage.ReadFull(from, start, start.Length))
                    {
                        throw new InvalidDataException("truncated package");
                    }
                    var name = UnityPackage.Field(header, 0, 100);
                    own.Add((name.StartsWith("./") ? name.Substring(2) : name).Split('/')[0]);
                    if ((type != '0' && type != '\0') || !name.EndsWith("/asset") || !IsYaml(start))
                    {
                        to.Write(header, 0, 512);
                        to.Write(start, 0, start.Length);
                        UnityPackage.Copy(from, padded - start.Length, to);
                        continue;
                    }
                    if (size > MaxText)
                    {
                        throw new InvalidDataException("text asset too large");
                    }
                    var body = new MemoryStream();
                    body.Write(start, 0, start.Length);
                    UnityPackage.Copy(from, padded - start.Length, body);
                    // Latin-1 keeps every byte as it is.
                    var latin = Encoding.GetEncoding(28591);
                    var text = Script.Replace(latin.GetString(body.GetBuffer(), 0, (int)size), m =>
                    {
                        if (!long.TryParse(m.Groups[1].Value, out long id) || !guids.TryGetValue(id, out var guid))
                        {
                            return m.Value;
                        }
                        references++;
                        return $"{{fileID: 11500000, guid: {guid}, type: 3}}";
                    });
                    Want(text);
                    Entry(to, header, latin.GetBytes(text));
                }
                foreach (var guid in needed)
                {
                    if (own.Contains(guid))
                    {
                        continue;
                    }
                    var (file, text, meta) = SdkAssets.Asset(guid);
                    Add(to, guid + "/asset", text);
                    Add(to, guid + "/asset.meta", meta);
                    Add(to, guid + "/pathname", file);
                    added++;
                }
                to.Write(new byte[1024], 0, 1024);
            }
            Debug.Log($"CIVBB rewrote {references} script references of {path} to stand-ins and added {added} SDK assets");
            return copy;
        }

        static bool IsYaml(byte[] start)
        {
            int at = start.Length > 2 && start[0] == 0xef && start[1] == 0xbb && start[2] == 0xbf ? 3 : 0;
            return start.Length >= at + 5 && Encoding.ASCII.GetString(start, at, 5) == "%YAML";
        }

        /// A file of a tar archive: its header, given the size, and its bytes.
        static void Entry(Stream to, byte[] header, byte[] body)
        {
            Resize(header, body.Length);
            to.Write(header, 0, 512);
            to.Write(body, 0, body.Length);
            to.Write(new byte[511], 0, (512 - body.Length % 512) % 512);
        }

        static void Add(Stream to, string name, string text)
        {
            var header = new byte[512];
            Encoding.ASCII.GetBytes(name).CopyTo(header, 0);
            header[156] = (byte)'0';
            Entry(to, header, Encoding.UTF8.GetBytes(text));
        }

        /// Puts a new size and the checksum that goes with it into a tar header.
        static void Resize(byte[] header, int size)
        {
            Encoding.ASCII.GetBytes(Convert.ToString(size, 8).PadLeft(11, '0') + "\0").CopyTo(header, 124);
            Encoding.ASCII.GetBytes("        ").CopyTo(header, 148);
            int sum = 0;
            foreach (var b in header)
            {
                sum += b;
            }
            Encoding.ASCII.GetBytes(Convert.ToString(sum, 8).PadLeft(6, '0') + "\0 ").CopyTo(header, 148);
        }

        /// The guid of each stand-in's file by the fileID of the class it stands for.
        static Dictionary<long, string> Guids()
        {
            var guids = new Dictionary<long, string>();
            foreach (var type in typeof(StandsForAttribute).Assembly.GetTypes())
            {
                var name = type.GetCustomAttribute<StandsForAttribute>()?.Name;
                if (name == null)
                {
                    continue;
                }
                var file = $"Packages/civbb.unity-exporter/Runtime/{type.Name}.cs";
                var guid = AssetDatabase.AssetPathToGUID(file);
                if (string.IsNullOrEmpty(guid))
                {
                    throw new FileNotFoundException("stand-in not imported", file);
                }
                guids.Add(FileId(name), guid);
            }
            return guids;
        }

        /// Unity's fileID of a class in a DLL: the first four bytes of the MD4 of "s\0\0\0", its namespace and its name.
        static int FileId(string fullName)
        {
            int dot = fullName.LastIndexOf('.');
            var hash = Md4(Encoding.UTF8.GetBytes("s\0\0\0" + fullName.Substring(0, dot) + fullName.Substring(dot + 1)));
            return unchecked((int)hash);
        }

        /// The first word of a message's MD4 (RFC 1320), which .NET lacks.
        static uint Md4(byte[] message)
        {
            var data = new byte[(message.Length + 8) / 64 * 64 + 64];
            message.CopyTo(data, 0);
            data[message.Length] = 0x80;
            BitConverter.GetBytes((ulong)message.Length * 8).CopyTo(data, data.Length - 8);
            var order = new[]
            {
                new[] { 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15 },
                new[] { 0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15 },
                new[] { 0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15 },
            };
            var shifts = new[] { new[] { 3, 7, 11, 19 }, new[] { 3, 5, 9, 13 }, new[] { 3, 9, 11, 15 } };
            var add = new uint[] { 0, 0x5a827999, 0x6ed9eba1 };
            uint a = 0x67452301, b = 0xefcdab89, c = 0x98badcfe, d = 0x10325476;
            unchecked
            {
                for (int block = 0; block < data.Length; block += 64)
                {
                    var (a0, b0, c0, d0) = (a, b, c, d);
                    for (int i = 0; i < 48; i++)
                    {
                        int round = i / 16, shift = shifts[round][i % 4];
                        uint f = round == 0 ? (b & c) | (~b & d) : round == 1 ? (b & c) | (b & d) | (c & d) : b ^ c ^ d;
                        uint x = a + f + BitConverter.ToUInt32(data, block + 4 * order[round][i % 16]) + add[round];
                        (a, b, c, d) = (d, (x << shift) | (x >> (32 - shift)), b, c);
                    }
                    (a, b, c, d) = (a + a0, b + b0, c + c0, d + d0);
                }
            }
            return a;
        }
    }
}
