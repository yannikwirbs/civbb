CIVBB: meeting friends                                       version @COMMIT@

CIVBB is a place to meet in VR or on a normal screen, with your own avatar. This is an early test version: two or more
people meet in a small test world, see each other move and talk. One of you is the host. Everybody needs the same zip.

You need Windows 10 or 11 (64 bit) and a graphics card with an up-to-date driver (Vulkan 1.3). Use headphones: there is
no echo cancellation yet. Nothing gets installed.


JOINING A FRIEND

1. Right-click the zip, "Extract All". Don't start anything from inside the zip.
2. If your friend sent you the folder "shared" separately, put it into the CIVBB folder, over the one that is there.
3. Double-click join.cmd. If Windows says it protected your PC: "More info", "Run anyway" (we are too small to be known).
4. Type the address your friend told you, and the number of your avatar. Enter takes what you chose last time.

Walk: W A S D, jump: Space, look: drag with the mouse. Hold T to talk. Tab opens the menu: volume, microphone, mirror, items.
In VR: start your headset's software first and answer y to "In the headset?". The window's title says whether you are
connected. Close the window to leave.


HOSTING

1. Extract the zip to a folder that stays. Put everybody's avatars (.civpkg) and the public keys they are signed with
   (.pub) into the folder "shared". Whoever has none gets a plain figure.
2. Double-click host.cmd. When Windows' firewall asks about civbb-node, tick both private and public networks and allow
   it. A second window opens, "CIVBB node": it is the meeting place and has to stay open. Then you join it yourself.
3. In your router, forward UDP port 7777 to this PC (often called "port forwarding" or "port sharing").
4. Now zip the whole CIVBB folder and send it to your friends, with your public address (your router shows it; a site
   such as "what is my IP" does too). It has to be an IPv4 address like 203.0.113.7.

You do step 4 once: next time host.cmd is enough, unless your address, somebody's avatar or a thing in the toy box changed.
For a new version, put the files of your "shared" folder into the new one, but keep the new one's folder "items", and send
that. What makes your node yours is a secret file outside this folder, %LOCALAPPDATA%\CIVBB\node.pem: never send that one to
anybody. The same goes for a key file without .pub.

Instead of your PC, a Linux server with Docker or Pelican can be the meeting place:
@SOURCE@/blob/main/docs/host-a-server.md


YOUR OWN AVATAR

With the avatar's project open in Unity (2022.3 or newer): Window > Package Manager, +, "Add package from git URL":
https://github.com/yannikwirbs/civbb.git?path=tools/unity-exporter
Then Tools > CIVBB > Export avatar, choose civbb.exe from this folder, press Export. Give the host the .civpkg and your
public key %LOCALAPPDATA%\CIVBB\signing.key.pub (rename it to yourname.pub) for the folder "shared". Never send signing.key.


THINGS TO HOLD

Open the menu (Tab, in VR the left menu button) and choose something on the page "Items": it appears in front of you. The
thing you would take has a white ring. Q takes it with the left hand, R with the right; the same key again puts it down. On
a gamepad these are the shoulder buttons. In VR, point at it or touch it and close your hand; open it to put it down.

To hand something over, the other one takes it while you hold it: an orange ring appears. Let go, and they have it.

A hat you hold you can wear: menu, "Items", "Wear", "Put on what I hold". It fits your avatar's head, whatever its size. The same
page has a part of the body each, where you take it off or move it a little; choose a dial, turn it, and click to keep it. In
first person you don't see your own hat, but the others do, and so does the mirror. In VR you can also take it off your head by
hand. Somebody else can put something on you only after you allow it: "Items", "Wear", "Others", their name.

Some things change what you see while you hold or wear them, and only you see that. To end it: O, or in VR a click on the
right stick (one hand only: that stick), or the menu: "Items", "Effects", "Stop effects". "Strength" on that page says how
much of it you want; all the way down means never. What somebody else puts on you does nothing until you take it in your hand.

"Put away what I hold" makes it disappear, "Clear all" everything; only the host has that. Everybody can have 8 things out.

The folder shared\items is the toy box. A few things are in it. The host can add more, up to 64. You need a model as a .glb
file (Blender exports it as glTF 2.0) as large as the real thing, upright, and seen from its front in Blender's front view.

1. Put the model, say mug.glb, into the CIVBB folder, and beside it a text file mug.toml:

      name = "Mug"

   People then hold it by its right side, thumb up. If that is wrong, add how the right hand holds it, in the model's metres:
   X to its left, Y up, Z to its front. The left hand does the same in the mirror.

      [grip]
      wrist = [-0.06, 0.05, -0.06]    # where the wrist is; the palm's middle is 6 cm further along the fingers
      fingers = [0.0, 0.0, 1.0]       # where straight fingers point: here to the front
      back = [-1.0, 0.0, 0.0]         # where the back of the hand looks: here to the right

   Something to wear also needs this, here for a hat. Its size follows the avatar that wears it:

      [wear]
      on = "head"               # head, face, back, hand or hips
      at = [0.0, 0.05, 0.0]     # where the top of the head is, in the model
      width = 0.18              # how wide the head is that it fits as you made it

   For the others, "at" and "width" are: face: between the eyes, and the head's width there. back: the skin between the
   shoulders, and from one shoulder to the other. hand: the wrist, and from there to the middle knuckle. hips: the middle of the
   body, and its width. If the model's front is not the wearer's, add front = [0.0, 0.0, -1.0]; on a hand that is where the
   fingers point, and up = [...] where its back looks. What is held in one hand goes onto the other.

   Something that changes the view also needs this; leave out what you don't want. All but waves are 0 to 1:

      [effects]
      hue = 0.25          # colours turn; hue_speed = 0.3 makes the turn swing to and fro
      wobble = 0.25       # the view waves; wobble_speed = 0.3, and waves = 4 (1 to 10)
      edges = 0.3         # dark rim; also grey, blur, blocks

   It can also lay an image of its own over the view: a square PNG or JPEG beside the settings file, shown in the middle,
   always half see-through at most. Its corners are cut: it shows as a circle. All but file are 0 to 1:

      [effects.image]
      file = "stars.png"   # square
      opacity = 1          # and size = 1; leave out for the most
      spin = 1             # turns, slowly; also pulse, zoom (both swing), speed (how fast they do)

2. Click into the address bar of the CIVBB folder's window, type cmd, press Enter, and type (the first line only once, ever):

      civbb keygen "%LOCALAPPDATA%\CIVBB\items.key"
      civbb build mug.glb --item mug.toml --key "%LOCALAPPDATA%\CIVBB\items.key" -o shared\items\mug.civpkg
      copy "%LOCALAPPDATA%\CIVBB\items.key.pub" shared\items

3. Close the window "CIVBB node", start host.cmd again, and give everybody the new folder shared\items. Who does not have it
   sees a plain box.

After a new version of CIVBB, build your own things again with its civbb.


WHEN IT DOES NOT WORK (the black window of join.cmd says why)

"please update CIVBB"          Your zip is older than the host's: ask for the new one.
"its host has to update"       The host's zip is older than yours.
"no join within 10 s"          Wrong address, or the port isn't open. Host: is the CIVBB node window open, is UDP 7777
"timed out"                    forwarded to this PC, did you allow civbb-node in the firewall ("Allow an app through
                               Windows Firewall")? Some internet providers give no public IPv4 address: ask yours.
"invalid peer certificate"     The file node.der in "shared" is not from this host: get the host's "shared" folder.
A friend is a plain figure     That avatar or its .pub key is not in your "shared", or it was built for another version.
"no OpenXR runtime"            Start SteamVR or your headset's software, and make it the active OpenXR runtime there.


CIVBB is open source: @SOURCE@
Client: MIT or Apache-2.0. Node: AGPL-3.0. Its source and all licences: folder "licences".
