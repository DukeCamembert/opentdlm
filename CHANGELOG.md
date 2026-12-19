# Changelog

What changed in each release. The release workflow copies the section of the release's tag into
the release notes. The same history is on the [wiki](https://github.com/DukeCamembert/opentdlm/wiki/Version-history).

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
