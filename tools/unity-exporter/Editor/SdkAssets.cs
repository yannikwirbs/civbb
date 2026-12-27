// The SDK's clips, blend trees and masks that avatars refer to, made anew for a project without the SDK (#217, ADR 0259).
// Their names and guids are those of avatar files and our own exports. The clips are empty and go by name (ADR 0042); the
// trees are ours, placed as the built-in locomotion is (`civbb-anim`).
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;

namespace Civbb.Exporter
{
    static class SdkAssets
    {
        /// Where a project without the SDK gets them.
        public const string Folder = "Assets/CivbbStandIns/";

        static readonly Dictionary<string, string> Clips = new Dictionary<string, string>
        {
            { "806c242c97b686d4bac4ad50defd1fdb", "proxy_afk" },
            { "2af7e07b1514ac14bafe50d6b79cd07e", "proxy_backflip" },
            { "7ef7e34d96d896449b71628c79d14280", "proxy_crouch_still" },
            { "3457094102e371c42a1dc43cd659accf", "proxy_crouch_walk_forward" },
            { "8466eec7b1f616648a737ed487def1f0", "proxy_crouch_walk_right" },
            { "5ea269fcea5866f46a7acd87566ae0a1", "proxy_crouch_walk_right_135" },
            { "1aa8b70341eb1a548819ab2de0a3dd15", "proxy_crouch_walk_right_45" },
            { "0d2e5f9cc00d88a48b7bbe6e2898a4b4", "proxy_dance" },
            { "4cf06429686164a45adaedb6a6e520a5", "proxy_die" },
            { "704174e3f5fd50044a762a02753e8bee", "proxy_fall_long" },
            { "a5f9dea4a0261414ab29c975b6f70fda", "proxy_fall_short" },
            { "523de46ec8739104f91a2b54fa49cdc7", "proxy_hands_fist" },
            { "fe8651e0359eacb49af5f71cc04eadd5", "proxy_hands_gun" },
            { "14980fc5fe40191418954549174fe63e", "proxy_hands_idle" },
            { "61a99b5de5e4b6d4c8ed51d9dfd9ddc7", "proxy_hands_idle2" },
            { "e519e4ad96b4b4b49901f99adce46a64", "proxy_hands_open" },
            { "c24dee443c8cd15498f706a6571d400f", "proxy_hands_peace" },
            { "db055938a2cca0849b43d69957171c7a", "proxy_hands_point" },
            { "219afa41c622312419dc6ac65e3657c3", "proxy_hands_rock" },
            { "9bad171d3023a114c8f42ea671be2af4", "proxy_hands_thumbs_up" },
            { "89bd787608751aa46a91bbb4478f52b2", "proxy_land_quick" },
            { "6b72ff6fb01b52d42af614751aa23f73", "proxy_landing" },
            { "6c9ee9cc637173d49b2993bca08c631a", "proxy_low_crawl_forward" },
            { "116d68f15e1f2f1498404645567c69d6", "proxy_low_crawl_right" },
            { "27c7823ed96449a46a0e416fdaa104c2", "proxy_low_crawl_still" },
            { "918c44c9b072e6549b41f11912f44876", "proxy_run_backward" },
            { "b6d456f2ed810364ebe3be917824b2e7", "proxy_run_forward" },
            { "e8f272970e172914e8e134af1a1a337e", "proxy_run_strafe_right" },
            { "83bb232deb6e1f345abe776aa2ea85ce", "proxy_run_strafe_right_135" },
            { "7f5045c3393abd04083addcb73707c1b", "proxy_run_strafe_right_45" },
            { "390816a8c9a0e634c8eb94e9907a8a81", "proxy_seated_clap" },
            { "593e00f8a0060b14ea6b289eb12f0db1", "proxy_seated_disapprove" },
            { "385699e4f9531f8468264ffc7c48d9ed", "proxy_seated_disbelief" },
            { "3aa84c817614d9a4e83d0250b9ac214e", "proxy_seated_drum" },
            { "b405e069574439846861d02dc0b5ee62", "proxy_seated_laugh" },
            { "f7da25fc68cda2748bf78e7ed01e28a4", "proxy_seated_point" },
            { "1791a673b68e05943baa8b96f0d44bd7", "proxy_seated_raise_hand" },
            { "fda92038a2576ec43ad296fc2b6528f6", "proxy_seated_shake_fist" },
            { "970f39cfa8501c741b71ad9eefeeb83d", "proxy_sit" },
            { "23dba0ec7d8ff8443bdfe3434c6b3130", "proxy_sprint_forward" },
            { "7359fa5b13647ba4986416b105f0d6dd", "proxy_stand_cheer" },
            { "44ce16481749f4c4baf0549d1bf3b3f3", "proxy_stand_clap" },
            { "498e9dfd6d870064184180c5e4a3fc59", "proxy_stand_point" },
            { "762c2cb22a9e6cc45803bd200a00c634", "proxy_stand_sadkick" },
            { "91e5518865a04934b82b8aba11398609", "proxy_stand_still" },
            { "c6a07915cc1a9a644af7a5a358a6d3f1", "proxy_stand_still3" },
            { "60873c431a64a744d87a5ad1e20bf886", "proxy_stand_wave" },
            { "954b4bdbab2834743b2e07d6621629e5", "proxy_strafe_right" },
            { "036e18dc9d3a7dd428f7d83bf5c65db4", "proxy_strafe_right_135" },
            { "95ec853e6c7731048be077df8b455bd0", "proxy_strafe_right_45" },
            { "ef56f98d2522d6b4387a112b015c6478", "proxy_supine_getup" },
            { "3f5e872b50a268c41a98ee9d299d2153", "proxy_walk_backward" },
            { "37dab4a2c63deb643bc9de4da0d212ed", "proxy_walk_forward" },
        };

        static readonly Dictionary<string, string> Trees = new Dictionary<string, string>
        {
            { "667633d86ecc9c0408e81156d77d9a83", "Prone" },
            { "b7ff0bc6ae31ce4458992fa6ce9f6897", "Standing" },
            { "1fe93258fe621c344be8713451c5104f", "Crouching" },
        };

        static readonly Dictionary<string, string> Masks = new Dictionary<string, string>
        {
            { "b2b8bad9583e56a46a3e21795e96ad92", "Fingers" },
            { "7ff0199655202a04eb175de45a6e078a", "LeftFingers" },
            { "903ce375d5f609d44b9f00b425d6eda9", "RightFingers" },
        };

        public static bool Knows(string guid) => Clips.ContainsKey(guid) || Trees.ContainsKey(guid) || Masks.ContainsKey(guid);

        /// A known guid's path, text and `.meta` text. A tree's text refers to its clips.
        public static (string path, string text, string meta) Asset(string guid)
        {
            var (name, extension, text) = Clips.TryGetValue(guid, out var clip)
                ? (clip, "anim", Head(74, 7400000, "AnimationClip", clip) + "  serializedVersion: 6\n")
                : Trees.TryGetValue(guid, out var tree) ? (tree, "asset", Tree(tree)) : (Masks[guid], "mask", Mask(Masks[guid]));
            return ($"{Folder}{name}.{extension}", text, $"fileFormatVersion: 2\nguid: {guid}\n");
        }

        static string Head(int type, int id, string kind, string name) =>
            $"%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!{type} &{id}\n{kind}:\n  m_ObjectHideFlags: 0\n" +
            "  m_CorrespondingSourceObject: {fileID: 0}\n  m_PrefabInstance: {fileID: 0}\n  m_PrefabAsset: {fileID: 0}\n" +
            $"  m_Name: {name}\n";

        /// The body parts a mask lets through, as Unity stores them: a 32-bit flag per `AvatarMaskBodyPart`.
        static string Mask(string name)
        {
            const int leftFingers = 7, rightFingers = 8, parts = 13;
            var flags = Enumerable.Range(0, parts).Select(i =>
                (i == leftFingers && name != "RightFingers") || (i == rightFingers && name != "LeftFingers") ? "01000000" : "00000000");
            return Head(319, 31900000, "AvatarMask", name) + $"  m_Mask: {string.Concat(flags)}\n  m_Elements: []\n";
        }

        /// A 2D directional tree over the velocity: standing at 2 m/s with runs at 4, crouching at 1, crawling at 0.5.
        static string Tree(string name)
        {
            var s = new StringBuilder(Head(206, 20600000, "BlendTree", name) + "  m_Childs:\n");
            void Child(string clip, float x, float y, bool mirror = false, float speed = 1)
            {
                string Text(float f) => f.ToString("R", CultureInfo.InvariantCulture);
                var guid = Clips.First(c => c.Value == "proxy_" + clip).Key;
                s.Append($"  - serializedVersion: 2\n    m_Motion: {{fileID: 7400000, guid: {guid}, type: 2}}\n" +
                    $"    m_Threshold: 0\n    m_Position: {{x: {Text(x)}, y: {Text(y)}}}\n    m_TimeScale: {Text(speed)}\n" +
                    $"    m_CycleOffset: 0\n    m_DirectBlendParameter: VelocityX\n    m_Mirror: {(mirror ? 1 : 0)}\n");
            }
            // To the right and, mirrored, to the left.
            void Sides(string clip, float x, float y)
            {
                Child(clip, x, y);
                Child(clip, -x, y, true);
            }
            const float d = 0.70710678f;
            if (name == "Standing")
            {
                Child("stand_still", 0, 0);
                Child("walk_forward", 0, 2);
                Child("walk_backward", 0, -2);
                Sides("strafe_right", 2, 0);
                Sides("strafe_right_45", 2 * d, 2 * d);
                Sides("strafe_right_135", 2 * d, -2 * d);
                Child("run_forward", 0, 4);
                Child("run_backward", 0, -4);
            }
            else if (name == "Crouching")
            {
                // The SDK has no clip backward: the forward one runs backwards.
                Child("crouch_still", 0, 0);
                Child("crouch_walk_forward", 0, 1);
                Child("crouch_walk_forward", 0, -1, speed: -1);
                Sides("crouch_walk_right", 1, 0);
                Sides("crouch_walk_right_45", d, d);
                Sides("crouch_walk_right_135", d, -d);
            }
            else
            {
                Child("low_crawl_still", 0, 0);
                Child("low_crawl_forward", 0, 0.5f);
                Child("low_crawl_forward", 0, -0.5f, speed: -1);
                Sides("low_crawl_right", 0.5f, 0);
            }
            return s + "  m_BlendParameter: VelocityX\n  m_BlendParameterY: VelocityZ\n  m_MinThreshold: 0\n" +
                "  m_MaxThreshold: 1\n  m_UseAutomaticThresholds: 1\n  m_NormalizedBlendValues: 0\n  m_BlendType: 2\n";
        }
    }
}
