# Automatic highlights

RiftClips prefers native game events. An approved live provider would come next, followed by match results and finally optional local OCR. Priority applies to the same moment. For example, a TFT result should never suppress an earlier augment selection. No provider is bundled, and no Overwolf installation or cloud account is required.

| Game | With OCR off | Additional English banners with OCR on |
| --- | --- | --- |
| League | Existing [Live Client Data](https://developer.riotgames.com/docs/lol#game-client-api) event rules | None |
| TFT | Experimental live match end or a matching local placement after capture ends | Augment choice, portal choice, victory and defeat |
| Valorant | Whole-window recording and test clips | Round and match results, spike planted, ace, clutch and flawless |
| Rainbow Six Siege | Whole-window recording and test clips | Round and match results and defuser planted |

Use Lightweight capture for games other than League. Enable automatic highlights and choose the OCR fallback in event settings if needed. The OCR preference is shared across these games and defaults off, including after upgrades. OCR may miss or misread banners. It runs locally and discards recognized text. When OCR is off, Valorant and Siege skip automatic buffering. Full recording and test clips remain available.

## TFT verification and limits

1. For manual game selection, select TFT and check the League folder. TFT shares League's game executable, so switch back before playing League. Full recording captures the selected window including menus.
2. During an active window, RiftClips checks the local Riot HTTPS service on port 2999. Only a TFT game mode and game clock from `/liveclientdata/gamestats` enable incremental `/liveclientdata/eventdata` reads. A recent `GameEnd` saves one highlight. No win or loss is inferred. The normal polling interval is at least two seconds, increasing to six seconds when unavailable.
3. The desktop client's `/lol-gameflow/v1/session` can supply an in-progress TFT game ID even when the live API is unavailable. When capture ends or a result banner finishes its five-second post-roll, RiftClips can hold one 25-second replay tail in memory. It checks `/lol-end-of-game/v1/tft-eog-stats` for up to 20 seconds. Only the same nonzero game ID and a local placement from 1 through 8 qualify. Without an eligible result, only a detected OCR outcome can save that tail. Reconfiguring or quitting discards any unresolved tail.
4. Verify on a real TFT match with OCR off first. Confirm the clip is for the correct game and compare any placement against the results screen. Repeat with OCR on to check duplicate suppression. A Classic match with TFT selected should produce no automatic clips once the other mode is identified. Do not share lockfiles or raw player data.

Riot documents the live API for League. Its [TFT docs](https://developer.riotgames.com/docs/tft) give no guarantee of a live round or augment feed. The [Overwolf TFT example](https://dev.overwolf.com/ow-native/live-game-data-gep/supported-games/teamfight-tactics/#live_client_data) shows Classic League data. The [desktop client API](https://developer.riotgames.com/docs/lol#league-client-api) is unsupported and can change. The [community schema](https://github.com/dysolix/hasagi-types/blob/master/swagger.json) describes the local result fields. Verify Riot product registration and endpoint disclosure before distribution.

## Provider decision

[Overwolf Native and Overwolf Electron](https://dev.overwolf.com/ow-native/getting-started/onboarding-resources/framework-overview/) offer game events. Electron can ship standalone but still requires the Overwolf runtime and an additional application stack. Neither is a drop-in feed for this Rust recorder. Check [game-specific access requirements](https://dev.overwolf.com/ow-native/guides/game-compliance/per-game-requirements/) before integrating a provider.

[Riot's Valorant API](https://developer.riotgames.com/docs/valorant) offers post-match data. A cloud integration would need approved access, player opt-in, account linking and reliable recording alignment. [Siege Match Replay](https://www.ubisoft.com/en-us/help/article/000100946) supplies replay files. We found no supported live event contract or reliable video timestamp mapping in that documentation. Neither source is imported here.
