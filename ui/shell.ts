import type {OrganizationId} from "../generated/OrganizationId.ts";
import type {Snapshot} from "../generated/Snapshot.ts";

import * as commands from "./commands.ts";

const buttons = new Map<OrganizationId, HTMLButtonElement>();

function create_button(organization_id: OrganizationId): HTMLButtonElement {
    const button = document.createElement("button");
    button.type = "button";
    button.addEventListener("click", () => {
        void commands.activate_organization(organization_id);
    });
    buttons.set(organization_id, button);
    return button;
}

// This keeps the elements that are there, so that a new unread count doesn't
// take the keyboard focus away.
function render({organizations, active_organization_id}: Snapshot): void {
    const list = document.querySelector("#organizations")!;
    for (const [organization_id, button] of buttons) {
        if (organizations.every((each) => each.organization_id !== organization_id)) {
            button.remove();
            buttons.delete(organization_id);
        }
    }
    for (const [index, {organization_id, name}] of organizations.entries()) {
        const button = buttons.get(organization_id) ?? create_button(organization_id);
        button.textContent = name;
        button.ariaCurrent = organization_id === active_organization_id ? "true" : null;
        const current = list.children[index];
        if (current !== button) {
            list.insertBefore(button, current ?? null);
        }
    }
}

// The page of an organization covers this element.
function place_page(element: Element): void {
    const {top, right, bottom, left} = element.getBoundingClientRect();
    void commands.place_page({
        top,
        right: window.innerWidth - right,
        bottom: window.innerHeight - bottom,
        left,
    });
}

export async function initialize(): Promise<void> {
    const page = document.querySelector("#page")!;
    new ResizeObserver(() => {
        place_page(page);
    }).observe(page);
    await commands.subscribe(render);
}
