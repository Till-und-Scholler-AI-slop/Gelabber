Gelabber, desktop app for Linux

Start it from this folder, the first time with the address of your server:
  ./gelabber-blood --server https://chat.example.org
libwgpu_native.so has to stay next to the program.

Launcher and links, for you alone and not as root:
  ./install.sh            adds Gelabber to the app launcher and opens gelabber:// links in it
  ./install.sh --remove   takes that back, the settings stay
Run it again after you moved the folder.

It needs a processor with AVX2 (x64: Intel from 2013, AMD from 2015) or ARMv8.2 (arm64), glibc 2.31 or
newer, a Vulkan driver (without a graphics card: Mesa's lavapipe) and the libraries
wayland-client, xkbcommon, xcb, xcb-randr, harfbuzz, fontconfig and freetype.
It uses the desktop's portals for files, links and keys, else zenity or kdialog.
Calls need libpulse (PipeWire or PulseAudio). Cameras and Live need GStreamer 1.18 or newer with its good, bad, ugly and
libav plugins, and sharing the screen the plugin of PipeWire and a portal for your desktop.

Settings and the log are in ~/.config/gelabber-blood, or in the folder that GELABBER_CONFIG_DIR names.
A new version is a new archive: unpack it over this folder.

THIRD-PARTY-NOTICES.txt lists the software of others in it with its licences.
