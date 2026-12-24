// The rail on the left: the organizations, and buttons for the whole app.

import {type TemplateResult, html, nothing, render} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";
import {repeat} from "lit-html/directives/repeat.js";
import assert from "minimalistic-assert";

import type {Connection} from "../generated/Connection.ts";
import type {OrganizationId} from "../generated/OrganizationId.ts";
import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";
import type {Snapshot} from "../generated/Snapshot.ts";

import * as actions from "./actions.ts";
import * as add_organization_page from "./add_organization_page.ts";
import * as commands from "./commands.ts";
import * as connection_mark from "./connection_mark.ts";
import type {ConnectionMark} from "./connection_mark.ts";
import {$t} from "./i18n.ts";
import {type IconName, render_icon} from "./icons.ts";
import * as organization_drag from "./organization_drag.ts";
import * as organization_ui from "./organization_ui.ts";
import {get_platform} from "./platform.ts";

// The organizations after these have no shortcut.
const LAST_SHORTCUT = 9;
const SCROLL_STEP = 3;

const element = document.createElement("nav");
element.className = "rail";

// The organizations that are at least half hidden below the list.
let below: OrganizationId[] = [];
let shown_organization_id: OrganizationId | null = null;
// False once the user has scrolled away from the open organization.
let is_open_organization_in_view = false;
let rail_height = 0;
let is_menu_from_key = false;
let last_snapshot: Snapshot | undefined;
// What a screen reader says after an organization has moved.
let announcement = "";

export function initialize(): HTMLElement {
    new ResizeObserver(follow_size).observe(element);
    organization_drag.initialize();
    return element;
}

export function update_rail(snapshot: Snapshot): void {
    if (last_snapshot !== undefined) {
        announcement = describe_move(last_snapshot, snapshot) ?? announcement;
    }
    last_snapshot = snapshot;
    element.ariaLabel = $t({defaultMessage: "Organizations"});
    const {active_organization_id, view, settings} = snapshot;
    element.hidden = !settings.settings.show_sidebar;
    element.classList.toggle("is-offline", !navigator.onLine);
    organization_drag.end_drag_if_list_changed(element.hidden ? [] : snapshot.organizations);
    keep_focus(() => {
        render(render_rail(snapshot), element);
    });
    update_below();
    const current_id = view === "organization" ? active_organization_id : null;
    if (current_id !== shown_organization_id) {
        shown_organization_id = current_id;
        // The button for more organizations takes some of the space, so this
        // comes after it.
        scroll_to_open_organization();
        update_below();
        check_open_organization();
    }
}

function open_organization_button(): HTMLElement | null {
    return element.querySelector<HTMLElement>('.org[aria-current="page"]');
}

function scroll_to_open_organization(): void {
    open_organization_button()?.scrollIntoView({block: "nearest"});
}

function check_open_organization(): void {
    const button = open_organization_button();
    const list = element.querySelector(".org-list");
    // The position of the list can have a fraction, unlike the other numbers.
    is_open_organization_in_view =
        button !== null &&
        list !== null &&
        button.offsetTop >= list.scrollTop - 1 &&
        button.offsetTop + button.offsetHeight <= list.scrollTop + list.clientHeight + 1;
}

function follow_scrolling(): void {
    update_below();
    // The web view reports scrolling before a new size. The window, and not
    // the user, may have hidden the organization then.
    if (element.clientHeight === rail_height) {
        check_open_organization();
    }
}

// A smaller window would otherwise cut off the open organization.
function follow_size(): void {
    rail_height = element.clientHeight;
    update_below();
    if (is_open_organization_in_view && !organization_drag.is_dragging()) {
        scroll_to_open_organization();
        update_below();
    }
}

// A button that moves in the list loses the focus.
function keep_focus(change: () => void): void {
    const focused = document.hasFocus() ? document.activeElement : null;
    // WebKit wouldn't show the focus that a script gives back.
    const is_focus_visible = focused?.matches(":focus-visible") === true;
    change();
    if (
        focused instanceof HTMLElement &&
        focused !== document.activeElement &&
        element.contains(focused)
    ) {
        focused.focus({focusVisible: is_focus_visible});
    }
}

// The user can also move an organization with its menu, so this can't be where
// the shell asks for it. Returns null if none has moved.
function describe_move(
    old_snapshot: Snapshot,
    {organizations, moved_organization_id}: Snapshot,
): string | null {
    const old_ids = old_snapshot.organizations.map(({organization_id}) => organization_id);
    const new_ids = organizations.map(({organization_id}) => organization_id);
    const has_new_order =
        old_ids.every((organization_id) => new_ids.includes(organization_id)) &&
        old_ids.some((organization_id, index) => organization_id !== new_ids[index]);
    const moved = organizations.find(
        ({organization_id}) => organization_id === moved_organization_id,
    );
    if (!has_new_order || moved === undefined) {
        return null;
    }
    return $t(
        {defaultMessage: "{name}: position {position, number} of {total, number}"},
        {
            name: organization_ui.get_display_name(moved),
            position: organizations.indexOf(moved) + 1,
            total: organizations.length,
        },
    );
}

// This needs the layout, so it runs after the list is drawn.
function update_below(): void {
    // The button that tells the count makes the list shorter, so more can be
    // below it once the button is there.
    if (count_below()) {
        count_below();
    }
}

// Returns whether anything changed.
function count_below(): boolean {
    const list = element.querySelector(".org-list");
    if (list === null || last_snapshot === undefined) {
        return false;
    }
    const buttons = [...list.querySelectorAll<HTMLElement>(".org")];
    const bottom = list.scrollTop + list.clientHeight;
    const now_below = last_snapshot.organizations
        .filter((_, index) => {
            const {offsetTop, offsetHeight} = buttons[index]!;
            return offsetTop + offsetHeight / 2 > bottom;
        })
        .map(({organization_id}) => organization_id);
    if (now_below.join(",") === below.join(",")) {
        return false;
    }
    below = now_below;
    render(render_rail(last_snapshot), element);
    return true;
}

function render_rail(snapshot: Snapshot): TemplateResult {
    const {organizations, active_organization_id, settings, view} = snapshot;
    const current_id = view === "organization" ? active_organization_id : null;
    const active = organizations.find((each) => each.organization_id === current_id);
    const is_loading =
        active !== undefined && (active.is_loading || active.connection.type === "loading");
    const {do_not_disturb} = settings.settings;
    const is_adding =
        view === "add_organization" || (view === "organization" && active === undefined);

    const list_class = `org-list ${below.length > 0 ? "has-more" : ""} ${organization_drag.is_dragging() ? "is-reordering" : ""}`;
    return html`<div class=${list_class} @scroll=${follow_scrolling}>
            ${repeat(
                organizations,
                ({organization_id}) => organization_id,
                (organization, index) =>
                    render_organization_button(organization, index, {
                        is_current: organization.organization_id === current_id,
                        organizations,
                    }),
            )}
        </div>
        ${render_more_button(organizations)}
        ${render_tool_button({
            icon_name: "plus",
            label: $t({defaultMessage: "Add organization"}),
            is_current: is_adding,
            on_click() {
                if (is_adding) {
                    // Nothing else would change. The user goes on typing.
                    add_organization_page.focus_address();
                } else {
                    actions.run_in_background(commands.show_view("add_organization"));
                }
            },
        })}
        <div class="rail-tools">
            ${render_tool_button({
                icon_name: do_not_disturb ? "mute" : "inherit",
                label: $t({defaultMessage: "Do not disturb"}),
                is_pressed: do_not_disturb,
                is_disabled: settings.locked.includes("do_not_disturb"),
                on_click() {
                    actions.change_setting("do_not_disturb", !do_not_disturb);
                },
                after_mouse_click: focus_page,
            })}
            ${render_tool_button({
                icon_name: "rotate-cw",
                label: is_loading
                    ? $t({defaultMessage: "Loading"})
                    : $t({defaultMessage: "Reload"}),
                is_spinning: is_loading,
                is_disabled: active === undefined,
                on_click() {
                    assert(active !== undefined);
                    actions.run_in_background(commands.reload_page(active.organization_id));
                },
                after_mouse_click: focus_page,
            })}
            ${render_tool_button({
                icon_name: "arrow-left",
                label: $t({defaultMessage: "Go back"}),
                is_disabled: !can_go_back(active),
                on_click() {
                    assert(active !== undefined);
                    actions.run_in_background(commands.go_back(active.organization_id));
                },
                after_mouse_click: focus_page,
            })}
            ${render_tool_button({
                icon_name: "gear",
                label: $t({defaultMessage: "Settings"}),
                is_current: view === "settings",
                on_click() {
                    actions.open_settings();
                },
            })}
        </div>
        <p class="visually-hidden" aria-live="polite">${announcement}</p>`;
}

// While the app draws the page, there is nothing to go back in.
function can_go_back(active: OrganizationSnapshot | undefined): boolean {
    if (active === undefined) {
        return false;
    }
    const {type} = active.connection;
    return active.can_go_back && (type === "connected" || type === "logged_out");
}

function render_organization_button(
    organization: OrganizationSnapshot,
    index: number,
    {is_current, organizations}: {is_current: boolean; organizations: OrganizationSnapshot[]},
): TemplateResult {
    const {organization_id, unread_count, connection} = organization;
    const digit = index < LAST_SHORTCUT ? index + 1 : null;
    return html`<button
        type="button"
        class="org ${connection.type === "failed" ? "has-problem" : ""} ${
            organization_drag.is_dragged(organization) ? "is-dragged" : ""
        }"
        title=${ifDefined(organization_drag.is_dragging() ? undefined : organization_ui.get_display_name(organization))}
        aria-label=${get_organization_label(organization)}
        aria-current=${ifDefined(is_current ? "page" : undefined)}
        aria-keyshortcuts=${ifDefined(digit === null ? undefined : get_aria_shortcut(digit))}
        @pointerdown=${(event: PointerEvent) => {
            organization_drag.start_press(event, index, organizations);
        }}
        @pointermove=${(event: PointerEvent) => {
            // There is no `pointerdown` while another button is pressed. After
            // the menu, WebKit still thinks that of the right button.
            if (event.button === 0 && event.buttons % 2 === 1) {
                organization_drag.start_press(event, index, organizations);
            }
        }}
        @click=${(event: MouseEvent) => {
            if (!organization_drag.is_end_of_drag(event)) {
                actions.run_in_background(commands.activate_organization(organization_id));
            }
        }}
        @keydown=${(event: KeyboardEvent) => {
            const step = get_step_from_key(event);
            if (step === null) {
                return;
            }
            event.preventDefault();
            // This list can be older than the last press of the key, so the app
            // works out the position.
            actions.run_in_background(commands.move_organization(organization_id, step));
        }}
        @contextmenu=${(event: MouseEvent) => {
            event.preventDefault();
            if (organization_drag.is_dragging()) {
                return;
            }
            // VoiceOver opens the menu with a simulated click, which takes the focus
            // from the button.
            if (!is_from_mouse(event) && event.currentTarget instanceof HTMLElement) {
                event.currentTarget.focus();
            }
            actions.run_in_background(open_menu(organization_id, event));
        }}
    >
        <span class="org-cell"
            >${organization_ui.render_organization_icon(organization)}${render_account_mark(organization)}${render_problem_mark(organization)}</span
        >${
            unread_count > 0
                ? html`<span class="count">${format_count(unread_count)}</span>`
                : nothing
        }<span class="org-shortcut">${digit === null ? "" : get_shortcut_text(digit)}</span>
    </button>`;
}

// Alt with an arrow moves the organization that has the focus.
function get_step_from_key({
    key,
    altKey,
    ctrlKey,
    metaKey,
    shiftKey,
}: KeyboardEvent): 1 | -1 | null {
    if (!altKey || ctrlKey || metaKey || shiftKey) {
        return null;
    }
    if (key === "ArrowUp") {
        return -1;
    }
    return key === "ArrowDown" ? 1 : null;
}

// Without a position, the menu opens at the mouse pointer. Under Wayland, the app
// doesn't know where that is.
function get_menu_position({buttons, clientX, clientY}: MouseEvent): [number, number] | null {
    return get_platform() === "macos" && buttons !== 0 ? null : [clientX, clientY];
}

async function open_menu(organization_id: OrganizationId, event: MouseEvent): Promise<void> {
    const is_mouse_used = is_from_mouse(event);
    is_menu_from_key = !is_mouse_used;
    try {
        // This takes until the menu has closed.
        await commands.open_organization_menu(
            organization_id,
            is_mouse_used,
            devicePixelRatio,
            get_menu_position(event),
        );
    } finally {
        is_menu_from_key = false;
    }
}

export function is_menu_open_from_key(): boolean {
    return is_menu_from_key;
}

// For a key, WebKitGTK also says that it was the right button, but not that it is
// down. On Windows, that button is up again by now.
function is_from_mouse({button, buttons}: MouseEvent): boolean {
    return buttons !== 0 || (get_platform() === "windows" && button === 2);
}

// Two accounts on one server have the same icon.
function render_account_mark({account}: OrganizationSnapshot): TemplateResult | typeof nothing {
    return account?.type === "user"
        ? html`<span class="org-account" aria-hidden="true">${account.mark}</span>`
        : nothing;
}

function get_organization_label(organization: OrganizationSnapshot): string {
    const {account, unread_count, connection} = organization;
    const name = organization_ui.get_display_name(organization);
    // The name of a new account already says that nobody is logged in.
    const is_in_name = account?.type === "logged_out" && connection.type === "logged_out";
    const mark = is_in_name ? null : get_shown_mark(connection);
    if (mark !== null) {
        const problem = mark.description;
        return unread_count > 0
            ? $t(
                  {defaultMessage: "{name}, {problem}, {unread_count, number} unread"},
                  {name, problem, unread_count},
              )
            : $t({defaultMessage: "{name}, {problem}"}, {name, problem});
    }
    return unread_count > 0
        ? $t({defaultMessage: "{name}, {unread_count, number} unread"}, {name, unread_count})
        : name;
}

// Without a network, every organization would have the same mark.
function get_shown_mark(connection: Connection): ConnectionMark | null {
    return navigator.onLine ? connection_mark.get_connection_mark(connection) : null;
}

function render_problem_mark({connection}: OrganizationSnapshot): TemplateResult | typeof nothing {
    if (get_shown_mark(connection) === null) {
        return nothing;
    }
    const is_logged_out = connection.type === "logged_out";
    return html`<span class="org-problem ${is_logged_out ? "is-logged-out" : ""}"
        >${render_icon(is_logged_out ? "log-in" : "exclamation-circle")}</span
    >`;
}

function get_shortcut_text(digit: number): string {
    return get_platform() === "macos" ? `⌘${digit}` : `Ctrl+${digit}`;
}

// The label of the button hides the text above from screen readers. This has
// the names of the keys that ARIA defines.
function get_aria_shortcut(digit: number): string {
    return get_platform() === "macos" ? `Meta+${digit}` : `Control+${digit}`;
}

function format_count(count: number): string {
    return count > 999 ? `${Math.floor(count / 1000)}K+` : String(count);
}

function render_more_button(organizations: OrganizationSnapshot[]): TemplateResult {
    const count = below.length;
    const unread_count = organizations
        .filter(({organization_id}) => below.includes(organization_id))
        .reduce((sum, organization) => sum + organization.unread_count, 0);
    const label =
        unread_count > 0
            ? $t(
                  {defaultMessage: "{count, number} more, {unread_count, number} unread"},
                  {count, unread_count},
              )
            : $t({defaultMessage: "{count, number} more"}, {count});
    return html`<button
        type="button"
        class="org-more"
        title=${label}
        aria-label=${label}
        ?hidden=${count === 0}
        @click=${scroll_down}
    >
        ${render_icon("chevron-down")}${
            unread_count > 0
                ? html`<span class="count">${format_count(unread_count)}</span>`
                : nothing
        }
    </button>`;
}

function scroll_down(): void {
    const list = element.querySelector(".org-list")!;
    const height = list.querySelector(".org")!.clientHeight;
    const is_still = matchMedia("(prefers-reduced-motion: reduce)").matches;
    list.scrollBy({top: SCROLL_STEP * height, behavior: is_still ? "instant" : "smooth"});
}

// The user goes on typing in the page.
function focus_page(): void {
    actions.run_in_background(commands.focus_page());
}

// A button that is turned off keeps the focus, since it can come back soon.
function render_tool_button({
    icon_name,
    label,
    on_click,
    after_mouse_click,
    is_spinning = false,
    is_disabled = false,
    is_current = false,
    is_pressed,
}: {
    icon_name: IconName;
    label: string;
    on_click: () => void;
    after_mouse_click?: () => void;
    is_spinning?: boolean;
    is_disabled?: boolean;
    is_current?: boolean;
    is_pressed?: boolean;
}): TemplateResult {
    return html`<button
        type="button"
        class="tool"
        title=${label}
        aria-label=${label}
        aria-current=${ifDefined(is_current ? "page" : undefined)}
        aria-disabled=${ifDefined(is_disabled ? "true" : undefined)}
        aria-pressed=${ifDefined(is_pressed)}
        @click=${({detail}: MouseEvent) => {
            if (is_disabled) {
                return;
            }
            on_click();
            // After a press of a key, the count of clicks is 0.
            if (detail > 0) {
                after_mouse_click?.();
            }
        }}
    >
        ${render_icon(icon_name, {is_spinning})}
    </button>`;
}
