// Plays clips on an AudioSource of the avatar.
using UnityEngine;

namespace Civbb.Exporter.StandIns
{
    [StandsFor("VRC.SDK3.Avatars.Components.VRCAnimatorPlayAudio")]
    public sealed class VRCAnimatorPlayAudio : StateMachineBehaviour
    {
        public enum ApplySettings { AlwaysApply, ApplyIfStopped, NeverApply }
        public enum Order { Random, UniqueRandom, Roundabout, Parameter }

        public string SourcePath;
        public AudioClip[] Clips = new AudioClip[0];
        public ApplySettings ClipsApplySettings, VolumeApplySettings, PitchApplySettings, LoopApplySettings;
        public Vector2 Volume = Vector2.one, Pitch = Vector2.one;
        public bool Loop;
        public bool StopOnEnter, PlayOnEnter, StopOnExit, PlayOnExit;
        public float DelayInSeconds;
        public Order PlaybackOrder;
        public string ParameterName;
    }
}
