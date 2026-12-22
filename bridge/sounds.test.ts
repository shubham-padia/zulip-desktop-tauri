// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import {mute_notification_sounds, watch_sounds} from "./sounds.ts";

const play = vi.fn(async () => {
    await Promise.resolve();
});
HTMLMediaElement.prototype.play = play;
watch_sounds();

beforeEach(() => {
    play.mockClear();
    mute_notification_sounds(true);
    document.body.innerHTML = `
        <audio id="notification">
            <source src="/static/audio/notification_sounds/ding.ogg" />
            <source src="/static/audio/notification_sounds/ding.mp3" />
        </audio>
        <video id="video" src="/user_uploads/1/ab/notification_sounds.mp4"></video>`;
});

async function start(selector: string): Promise<void> {
    await document.querySelector<HTMLMediaElement>(selector)!.play();
}

test("notification sounds can be muted", async () => {
    await start("#notification");
    expect(play).not.toHaveBeenCalled();

    mute_notification_sounds(false);
    await start("#notification");
    expect(play).toHaveBeenCalledOnce();
});

test("a video in a message always plays", async () => {
    await start("#video");

    expect(play).toHaveBeenCalledOnce();
});
