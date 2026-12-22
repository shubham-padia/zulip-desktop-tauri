// Lets the user turn off the sounds that announce new messages. The web app
// plays them itself, and has no way for the app to stop them.

// Everything else that plays is something that the user started, such as a
// video in a message.
const SOUNDS_PATH = "/static/audio/notification_sounds/";

let are_muted = false;

export function mute_notification_sounds(new_value: boolean): void {
    are_muted = new_value;
}

function is_notification_sound(element: HTMLMediaElement): boolean {
    // The first is empty until the web view has chosen between the others.
    const sources = [...element.querySelectorAll("source")].map(({src}) => src);
    return [element.currentSrc, ...sources].some(
        (address) => URL.canParse(address) && new URL(address).pathname.startsWith(SOUNDS_PATH),
    );
}

export function watch_sounds(): void {
    // It is called below on the element that it belongs to.
    // eslint-disable-next-line @typescript-eslint/unbound-method
    const {play} = HTMLMediaElement.prototype;
    HTMLMediaElement.prototype.play = async function (this: HTMLMediaElement) {
        if (!are_muted || !is_notification_sound(this)) {
            await play.call(this);
        }
    };
}
