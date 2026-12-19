# Store page

Everything Meta's store asks for on a product page, as far as it can be prepared without an account. Rules read on 19 Dec 2026: [pictures](https://developers.meta.com/horizon/resources/asset-guidelines/), [words and fields](https://developers.meta.com/vr/resources/publish-app-metadata), [privacy policy](https://developers.meta.com/vr/resources/vrc-quest-privacy-1/). The technical checks are in [lw2's audit](../research/lw2-20261219-store-checks.md).

## Pictures

The **Store art** workflow draws them with the game's own renderer (`crates/quest/src/bin/screenshot/store.rs`), adds the icons and fails if a size or format is wrong (`tools/store_art.py`). Download the `store-art` artifact; `sheet.jpg` shows all of them. Run the workflow by hand with **Every song** ticked to choose other scenes, then set `SHOTS` or `COVER` at the top of `store.rs`.

| File | Use |
| --- | --- |
| `hero`, `cover-landscape`, `cover-square`, `cover-portrait`, `mini-landscape` | Covers |
| `logo` | The name on a clear background |
| `icon`, `icon-background`, `icon-foreground` | Flat and spatial icon |
| `shot-*` | Five screenshots: frames of play by a simulated player, HUD included |

Covers are posed from the game's own land, guns and creatures. Screenshots are not: Meta wants real play without added text. **Not checked:** Meta's bleed templates are Photoshop files nobody has opened, so lay the covers over them before uploading.

## Words (draft)

**Name** (40 characters at most): Pulsefire

**Short description** (500 at most):

> Shoot to the beat. Targets fly at you in time with the music: hit each one on its beat, lean past walls, duck under beams and keep your streak alive through twelve worlds built of voxels, each with its own song.

**Long description** (1500 at most):

> Two blasters, twelve songs, twelve worlds.
>
> Every target arrives on a beat. Fire on time and it bursts in key with the music. Keep your combo going and the song itself grows, layer by layer.
>
> • Four difficulties for every song, from first shots to Expert
> • Armoured, splitting and shielded creatures, twins, bursts, holds and mines
> • Walls to lean past, beams to duck under, and a giant in the final drop
> • Tour, Endless and a new Daily run
> • Practise any section, at full speed or slower
> • Stars, missions and medals that open songs, arenas and blasters
> • Four player slots and replays
>
> Play standing or seated, with two hands or one. Turn obstacles down or off, reduce motion, choose your hand colours, and calibrate sound and picture for your headphones.
>
> All music and sound is made by the game as you play. No account, no ads, no purchases, no connection needed.

**Fields**

| Field | Suggestion |
| --- | --- |
| Category, genres | Games: Music & Rhythm, Shooter |
| Game modes | Single player |
| Controllers | Touch Plus. No hand tracking |
| Player modes | Standing. Sitting only after a whole song has been played in SIT on the headset |
| Comfort | Moderate, the owner's call after playing: the land glides forward steadily, and walls ask for leaning |
| Internet | Not required |
| Purchases, ads, social | None |

## Privacy policy (draft)

Needs a public HTTPS address without a login, and the owner's name and contact. Facts checked in the [manifest](../../android/app/src/main/AndroidManifest.xml): no internet permission, only OpenXR's two, and Android backup is off.

> **Pulsefire privacy policy**
>
> Pulsefire does not collect, send or share any data. It has no internet access, no accounts, no ads and no analytics.
>
> Settings, scores, calibration and replays of your best runs (the movement of your head and controllers during a song) are kept on your headset only, so that the game can show them to you. Uninstalling Pulsefire deletes them.
>
> Questions: [contact address]
>
> Last changed: [date]

## Still missing

- The owner's Meta developer account, publisher name, support address and policy address
- The age rating questionnaire (IARC), filled in from the dashboard
- A trailer of 30 seconds to 2 minutes, best recorded on the headset. Until then there is a drawn one, below

## Film

The **Film** workflow draws the game in motion, with its own sound, from a simulated player's run. It needs no headset: anyone can look at a song and listen to it.

```
gh workflow run film.yml                                  # the trailer, 1080p
gh workflow run film.yml -f what="salt-radio hard 64 16"  # from beat 64, 16 bars
```

The `film` artifact holds the MP4 and its sound as WAV. The takes are listed in `trailer()` in `quest/src/bin/screenshot/film.rs`. It shows one flat eye at 30 pictures a second, so it says nothing about depth, comfort, latency or the headset's frame rate.
