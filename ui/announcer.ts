import * as actions from "./actions.ts";
import * as commands from "./commands.ts";

const LIVE_REGIONS = '[aria-live], [role="alert"], [role="status"]';

// On Linux, WebKit tells a screen reader nothing about live regions. So the app
// lets it say what changed in them.
export function announce_live_regions(root: HTMLElement): void {
    const observer = new MutationObserver((mutations) => {
        const changed_regions = new Set(mutations.flatMap((mutation) => find_regions(mutation)));
        for (const region of changed_regions) {
            const text = region.textContent.replaceAll(/\s+/gu, " ").trim();
            if (region.isConnected && text !== "") {
                actions.run_in_background(commands.announce(text));
            }
        }
    });
    observer.observe(root, {childList: true, characterData: true, subtree: true});
}

function find_regions({target, addedNodes: added_nodes}: MutationRecord): Element[] {
    const element = target instanceof Element ? target : target.parentElement;
    const region = element?.closest(LIVE_REGIONS);
    if (region !== null && region !== undefined) {
        return [region];
    }
    // As with a live region, only an alert says what it has from the start.
    return [...added_nodes].flatMap((node) =>
        node instanceof Element
            ? [node, ...node.querySelectorAll("*")].filter(({role}) => role === "alert")
            : [],
    );
}
