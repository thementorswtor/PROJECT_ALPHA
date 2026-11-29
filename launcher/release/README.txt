PROJECT ALPHA - LAUNCHER
========================

Versão em português: LEIA-ME.txt

Project Alpha runs the console game you already own on your PC. This launcher (ProjectAlpha.exe)
detects your PC, picks the most stable settings for it, explains the reason for each one,
prepares everything and opens the game.


WHAT YOU NEED
-------------
- Windows 10 or 11 (64-bit).
- An NVIDIA graphics card (RTX recommended, for DLSS). Testing was done on an RTX 4060 8 GB with
  16 GB of RAM.
- Your game's folder (the one with game_scarlett_master.exe).
- Internet only to download the missing files the first time (the launcher asks first).


INSTALLING
----------
1. Extract the whole zip into a folder of yours, for example C:\Games\ProjectAlpha.
   Do not use "Program Files": the launcher needs to write files there.
2. Keep ProjectAlpha.exe and victory.exe together, in the same folder.
3. Open ProjectAlpha.exe.

Nothing else needs installing. If Windows warns about an unknown program, click "More info" and
then "Run anyway".


FIRST RUN: THE WIZARD
---------------------
The first time, the launcher opens a wizard with 7 steps:

1. Game folder - pick your game's folder (the launcher also looks for it by itself).
2. Your PC - the launcher shows your hardware and the settings it picked, each with its reason.
   Optional: "Set up with AI" asks Claude for a second opinion, which adjusts the settings by
   itself (only what is safe for your PC) and has "Undo".
3. Setup - your graphics card's files. DLSS (NVIDIA, ~70 MB) and Direct3D 12 (Microsoft,
   ~22 MB) are downloaded from their official sources when you click.
4. Checks - what can stop the game from opening or bring it down. Red needs fixing; yellow is a
   warning.
5. Shaders - prepares the game's effects before you play (recommended; see below).
6. Reports - an anonymous summary of each session, to help improve everyone's settings. You
   turn it on or off right there.
7. Ready - press PLAY.

Everything can be changed later, on the launcher's pages. "Restore recommended" goes back to the
automatic choices.


SHADERS: PREPARE BEFORE YOU PLAY
--------------------------------
Shaders are the small programs that draw each of the game's effects (light, shadow, water...).
The console's have to be translated for your card. Without preparing, this happens while you
play: the first sessions stutter, things show up late and less memory is left.

- Before the first time: in the wizard, Shaders step, click "Prepare now". It takes a few
  minutes. Do not open the game at the same time.
- After playing once or twice: run "Prepare everything" in "Shaders and pipelines". The start of
  your sessions gets much smoother.
- After updating Project Alpha or your graphics driver: run "Prepare everything" again.
- You can stop whenever you want: next time it goes on from where it stopped.

The "Learn more" button, in the Shaders step, explains it all at an easy pace.


IN THE GAME
-----------
- F1: settings menu. SAVE AND RESTART reopens the game through the launcher with your changes.
  PRELOAD SHADERS closes the game, prepares the shaders in a window and opens it again.
- F3: statistics (FPS and memory).
- With mouse and keyboard on, F1 also frees the mouse and has the key bindings.


IF SOMETHING GOES WRONG
-----------------------
When the game closes, the launcher tells you why. The most common cases:

- "Out of RAM": close the browser, Discord and other heavy programs; use Series S; keep frame
  generation and ray tracing off.
- "The GPU hung (video memory)": use Series S; mip drop on automatic or 1; ray tracing off.
- Stutter: prepare the shaders (see above).

To ask for help: in "Logs and history", click "Export logs" and send the zip on the Project Alpha
Discord (https://discord.gg/YhvqMpd7d). The zip carries neither your user name nor your folders.


WHERE THINGS ARE
----------------
- Settings, logs and the shader cache: %LOCALAPPDATA%\victory\
  (paste that into File Explorer's address bar)
- Saves: the launcher's "Saves" page shows the folder and makes backups.

None of this is in the launcher's folder, so updating does not erase your settings or your
saves.


UPDATES
-------
The launcher tells you when there is a new version (it checks GitHub at most once a day, sending
nothing about your PC). To update, download the new zip and extract it over the old folder.
Then prepare the shaders again.


PRIVACY
-------
- "Set up with AI" sends only the hardware, the settings and a summary of the last sessions. No
  user name and no folders. "See what will be sent" shows it all first.
- Session reports carry no user name and no folders. You turn them on or off in the Reports step
  or in Settings, and "Delete my data" deletes yours from the server.
