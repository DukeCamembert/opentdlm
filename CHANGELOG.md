# Changelog

What changed in each release. The release workflow copies the section of the release's tag into
the release notes. The same history is on the [wiki](https://github.com/DukeCamembert/opentdlm/wiki/Version-history).

## v0.1.5 (2026-12-24)

### Improvements over the original

- **Autosave.** The career is saved into the save in use after every race (every mode but the
  demo) and when you quit. The game remembers which save that is and loads it at startup. In the
  24 Hours the race is also saved at every pit stop; Amateur and Professional resume it, and a
  finished 24 Hours deletes it.
- **Car setup in `lemans.ini`.** The setup block of `lemans.ini` is read at startup and written on
  exit, and it always keeps your own car setup. The original could store there a setup imposed by
  a cup.
- **Challenge ribbon.** The ribbon moves once per race step (30 per second). It used to move once
  per drawn frame, so it changed lines too fast at high frame rates.

### Launcher

- **Update check when it opens.** The launcher looks for a newer release on GitHub when it opens,
  as the setup already did, and shows a notice with **See what's new** if there is one. Without
  internet it shows nothing and works as usual. **Check for Updates** still checks on request.

### Fixes

- **Car codes.** The four car codes now open the test race at Le Mans, as in the original. Every
  test race, the Test Car included, draws the practice sky.
- **Weather.** A race with no weather of its own keeps the weather of the previous race, as in the
  original.
- **Rain trail.** In rain, the cars leave the original's spray of drops behind their wheels.
- **Opponents' view.** Each opponent keeps its own view, which the outside camera uses.
- **Particles and impacts** happen in the same order as in the original, inside each car's step.
- **Challenge.** The top strip is drawn under the panels, icons and ribbon, as in the original.
- **Defaults without `lemans.ini`**, read from the original: traction control on, fuel 1.0, volumes
  at the maximum, 40 sound channels when no sound device is found.
- **The car setup in the save** is kept as in the original.
- **Car recovery** uses the lowest point of the track, read from the track file as the original
  does.
- **Laps.** The lap and sector lines are always the track's own points, as in the original.
- **Footers.** The help line at the bottom of the Controller Options and Calibration screens
  follows the selected line, as in the original.

### Recording helpers

- `LM24_AI_PLAYER=1` lets the AI drive your car. `LM24_CAM_CAR=1` makes Page Down / Page Up change
  the car the TV cameras follow, and Home goes back to yours. F10 hides and shows the race HUD;
  `LM24_NO_HUD=1` starts the race without it.

### Viewer

- **Position.** A readout of the camera's position.

## v0.1.4 (2026-12-22)

### Improvements over the original

- **Interpolation.** New line in Video Detail Options, on by default. The race still runs at 30
  steps per second, but each frame draws the cars and the camera between the last two steps, so
  movement is smooth above 30 frames per second. The picture is at most one step (1/30 s) behind
  the race; the physics, the AI and the sound do not change. Camera cuts and cars that jump (the
  repositioner, the pits) are not interpolated. Particles, sparks, tyre marks, rain and the
  headlights on the track are still drawn at 30 per second. Set it to Off to get the original's
  one frame per step.
- **Max Draw Distance.** New line in Video Detail Options, on by default. The race draws the
  objects of the whole map and the cars at any distance, instead of the original's 17 cells of the
  track grid ahead of the camera. The weather fog does not change (it stays at
  17 cells). Set it to Off for the original's range.

### Performance

- **Track colours.** The track meshes are no longer rewritten after loading. The colour of each
  track vertex (the time of day and the headlights) lives in a single table that a vertex shader
  reads, with the same formulas as before. Frames where the light changes went from 34–40 ms to
  21–23 ms in the 24 Hours at night with Max Draw Distance, and the image is pixel-identical.

### Fixes

- **Pit menu.** With the pit menu open, the race HUD (speedometer, panels, boxes, clock) is no
  longer drawn under it, as in the original. The notices and the SAVE GAME warning stay.
- **Radio warnings.** The worn tyres / hot engine and blown engine warnings now reach the
  commentator. As in the original, each warning is said once until the car recovers, and none is
  said during a replay. The Arcade time-out line is also silent in replays.
- **AI driving the player's car.** When the AI drives the player's car into the pits, it now takes
  the same pit-stop decision as the opponents.
- **Sound.** On a camera cut the track sounds no longer get a Doppler jump.
- **Test Car telemetry.** As in the original, the telemetry is not cleared between test races:
  each race records over what the previous one left.

### Viewer

- **Car LOD.** A new box in the Car section picks one of the car's 4 models, from 0 (the finest)
  to 3 (the coarsest). `LM24_CAR_LOD`, if set, wins over it.
- **Drawing.** A new section with two switches: triangle edges (wireframe) over the whole scene,
  and bilinear texture filtering (on by default; off shows each texture pixel as a square).
- **TGA and F24 files from any folder.** A new source in the Images tab lists every `.tga` and
  `.f24` of a folder you type, with its subfolders (for example the `Data` folder of another
  version of the game), and shows them.

## v0.1.3 (2026-12-21)

### Improvements over the original

- **HD Sky.** New line in Options → Video Options → Video Detail Options (Off by default). It
  makes the race use `sky4.dat` from the installation: the same sky at twice the resolution. The
  original ships this file but never uses it. The viewer takes `LM24_HD_SKY=1`.
- **Car Detail Max.** Car Detail gets a fourth value after High, on by default. With Max the cars
  are always drawn with their finest model, with shadow and glow, at any distance. Low, Medium and
  High behave as in the original (see below).
- **FPS counter.** F12 shows the frames drawn per second and, during a race, the race steps per
  second (30 = real time). `LM24_FPS=1` starts with it shown; every 5 s a `fps:` line goes to the
  log, and each frame slower than 33 ms writes a `fps: slow frame` line with the time of the race,
  the HUD and the rest.
- **V-Sync and Frame Limit.** Two new lines in Video Detail Options, both Off by default as in the
  original. V-Sync makes each frame wait for the monitor (no tearing). Frame Limit caps the frames
  per second at 30, 60, 75, 120, 144, 165 or 240, in the menus and in races. `LM24_RES` no longer
  switches V-Sync on; the menu line decides.

### Performance

- **Fewer redraws between race steps.** The race runs at 30 steps per second and the screen is
  drawn more often. The HUD is no longer rebuilt when it has not changed, and the car lights,
  shadows, glow, particles, tyre marks, rain, fog and dents are only redrawn after a race step.
  What is shown does not change.

### Fixes

- **Car level of detail.** With Car Detail Low, Medium or High, each car switches between its four
  models by distance from the camera, with the thresholds of that setting, as in the original. Far
  cars lose their shadow, glow and part of their smoke.
- **Car lighting.** The body light and the glow of each car are recomputed at the original's
  pace, and the camera car is the one the camera follows (also in replays and in the demo).
- **Car glow.** It follows the Car Specular option of the video menu, and it is drawn between the
  track and the objects, as in the original.
- **Car shadows.** The shadow keeps the original's corners and sun direction.
- **24 Hours.** The rain starts from the weather of the first condition of the race instead of
  always dry. The moment each opponent switches its headlights on and off is drawn as in the
  original, from the race load and after a restart. The grid is released at the end of the
  opening, without waiting for a key.
- **Sound.** The Doppler effect of the track sounds follows the original more closely.

## v0.1.2 (2026-12-19)

Hotfix.

- **Videos.** The game no longer opens a command prompt window every time it plays a video, and
  the videos no longer stall the game while they open.

## v0.1.1 (2026-12-19)

### Fixes

- **Startup freeze.** The game could freeze at startup while setting the window icon. Fixed.
- **Replay.** The Time Attack and Challenge replays no longer draw the top band or the race HUD:
  as in the original, only the blinking replay symbol is shown. The replay now records the whole
  player input, so a race driven with a steering wheel or a gamepad replays correctly instead of
  driving into a wall.
- **Chase camera.** The distance from the car now depends on each car's size, as in the original.
- **Le Mans with qualifying.** The switch from qualifying to the race now works: the race starts in
  the order of the qualifying times, and the cars stay visible after the switch. The qualifying
  strip shows the labels, times and differences.
- **24 Hours.** The race clock stops in the pause menu. Skipping the opening also silences the
  commentary lines still waiting. The top strip and the 24 Hours overlay run at the original's
  pace.
- **Night.** AI cars switch their headlights on at night, with the lights placed on each car's own
  model. The lit windows and signs of the track fade in at night.
- **Car models.** Triangles drawn the wrong way round on some cars are corrected (the Porsche 993
  GT2 wings).
- **Weather.** The weather icon on the Le Mans track screen shows the drawn weather.
- **Championship.** The e-mails open on the list, as in the original. The End of Season notice is
  shown after Season Results and after Skip to Next Season. The Season Results and Le Mans Results
  screens accept Esc. The extra offers are unlocked and saved as in the original. The tyres and the
  weather of each round follow the original.
- **Menus.** Many screens now follow the original more closely: Back on the Next Race and e-mail
  screens, held arrows repeating every 0.1 s, the save name on New Game and on the save screen,
  the number of rows shown on several lists, the code flash, and screen sounds.
- **Sound.** The openings of the championship and 24 Hours sessions play at half volume, as in the
  original.
- The soft slick tyres are named *Soft*.

### Additions

- **Car viewer.** H hides the menus (also from a button in the top bar), previous and next car
  buttons, an automatic orbit around the car, and the camera is kept when the car, sky or darkness
  changes.
- **Project icon.** The game and the installer have their own icon.

## v0.1.0 (2026-12-16)

First public version.

- The whole game the original can reach: menus, career and cups, and every race mode, including
  the full 24 Hours with day and night, weather, pit stops and commentary.
- New settings: resolution with widescreen and ultrawide, display mode, controller type, music
  source, CD drive, pause music and unlimited sound channels. See
  [Improvements over the main game](https://github.com/DukeCamembert/opentdlm/wiki/Improvements-over-the-main-game).
- Keyboard, DualShock 4, Xbox controllers and DirectInput steering wheels with force feedback.
- Installer and portable zip, with FFmpeg for the game's videos.
- Car viewer.
