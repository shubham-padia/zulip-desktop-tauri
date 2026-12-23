import {type TemplateResult, html, render} from "lit-html";
import {keyed} from "lit-html/directives/keyed.js";
import assert from "minimalistic-assert";

import {listen_for_alt} from "../bridge/alt_key.ts";
import {is_area_key} from "../bridge/area_key.ts";
import {keep_clipboard} from "../bridge/empty_copy.ts";
import {listen_for_menu_keys} from "../bridge/menu_keys.ts";
import type {OrganizationId} from "../generated/OrganizationId.ts";
import type {OrganizationSnapshot} from "../generated/OrganizationSnapshot.ts";
import type {Snapshot} from "../generated/Snapshot.ts";
import type {View} from "../generated/View.ts";

import * as actions from "./actions.ts";
import * as add_organization_page from "./add_organization_page.ts";
import {announce_live_regions} from "./announcer.ts";
import * as commands from "./commands.ts";
import * as connection_page from "./connection_page.ts";
import {$t, set_translation} from "./i18n.ts";
import * as notice from "./notice.ts";
import * as organization_ui from "./organization_ui.ts";
import {get_platform} from "./platform.ts";
import * as rail from "./rail.ts";
import {set_draw} from "./redraw.ts";
import * as settings_page from "./settings/settings_page.ts";
import {settings_state} from "./settings/settings_state.ts";

// Without any organization, the form to add one welcomes the user.
type ShellView = View | "welcome";

const pane = document.createElement("div");
pane.className = "pane";

let last_snapshot: Snapshot | undefined;
let shown_language: string | null | undefined;
let shown_view: ShellView | undefined;
let countdown: ReturnType<typeof setTimeout> | undefined;
let shown_problem:
    {organization_id: OrganizationId; title: string; announcement: string} | undefined;

let control_before_menu: HTMLElement | undefined;

// The page of an organization covers this element.
let web_area: Element | null = null;
let web_area_observer: ResizeObserver;

export async function initialize(): Promise<void> {
    document.body.replaceChildren(rail.initialize(), pane);
    if (get_platform() === "linux") {
        announce_live_regions(document.body);
    }
    web_area_observer = new ResizeObserver(place_page);
    follow_pixel_ratio();
    set_draw(draw);
    window.addEventListener("online", () => {
        actions.run_in_background(commands.retry_connection(null));
        organization_ui.forget_broken_icons();
        draw();
    });
    window.addEventListener("offline", draw);
    document.addEventListener("keydown", handle_keydown);
    keep_clipboard();
    // On macOS, this does nothing.
    listen_for_alt((event) => {
        event.preventDefault();
        actions.run_in_background(commands.show_menu_bar());
    });
    if (get_platform() === "windows") {
        listen_for_menu_keys(() => {
            actions.run_in_background(commands.follow_menu_keys());
        });
    }
    window.addEventListener("blur", leave_controls);
    window.addEventListener("focus", () => {
        return_from_menu();
        focus_problem();
    });
    // The user pressed F6 in the page of an organization.
    window.addEventListener("focus-rail", () => {
        if (!focus_area(get_rail_or_notice())) {
            actions.run_in_background(commands.focus_page());
        }
    });
    document.addEventListener("contextmenu", handle_contextmenu);
    await load_translation();
    await commands.subscribe((new_snapshot) => {
        organization_ui.forget_icons_of_changed(
            last_snapshot?.organizations ?? [],
            new_snapshot.organizations,
        );
        last_snapshot = new_snapshot;
        draw();
        follow_language(new_snapshot);
    });
}

function follow_language({settings}: Snapshot): void {
    const {language} = settings.settings;
    const has_changed = shown_language !== undefined && shown_language !== language;
    shown_language = language;
    if (has_changed) {
        void load_translation();
    }
}

// Without a translation, the text stays as it is.
async function load_translation(): Promise<void> {
    try {
        set_translation(await commands.get_translation());
        draw();
        // The rail moves to the other side for some languages. That moves the
        // area, but doesn't change its size.
        if (web_area !== null) {
            place_page();
        }
    } catch (error) {
        console.error(error);
    }
}

function draw(): void {
    if (last_snapshot === undefined) {
        return;
    }
    const {settings, locked} = last_snapshot.settings;
    const snapshot = {
        ...last_snapshot,
        settings: {settings: actions.apply_unsaved_settings(settings), locked},
    };
    show_theme(snapshot);
    document.body.hidden = false;
    connection_page.follow_connections(snapshot.organizations);
    clearTimeout(countdown);
    const is_first_start = snapshot.view !== "settings" && snapshot.organizations.length === 0;
    const view = is_first_start ? "welcome" : snapshot.view;
    const is_view_new = view !== shown_view;
    if (is_view_new) {
        prepare_view(view, shown_view);
        shown_view = view;
    }
    // This also starts and ends the notice about the full screen.
    const shown_notice = notice.render_notice(snapshot);
    document.title = get_window_title(snapshot);
    keep_focus(() => {
        rail.update_rail(snapshot);
        render(
            html`<p class="visually-hidden" aria-live="polite">
                    ${get_page_announcement(snapshot)}
                </p>
                <p class="visually-hidden" aria-live="polite">
                    ${notice.get_notice_announcement(snapshot)}
                </p>
                ${shown_notice}${render_page(snapshot)}`,
            pane,
        );
    });
    follow_web_area();
    if (is_view_new) {
        focus_view(view);
    }
    focus_problem();
}

function prepare_view(view: ShellView, view_before: ShellView | undefined): void {
    if (view === "settings") {
        settings_state.visit += 1;
        settings_state.section_visit += 1;
        // The user can look at the settings in the middle of adding an
        // organization.
        settings_state.view_before =
            view_before === "add_organization" ? "add_organization" : "organization";
    } else if (view === "organization") {
        // A look at the settings doesn't end what the user was doing, but this
        // does. It also stops an attempt to connect.
        add_organization_page.reset_add_organization_page();
    }
}

function focus_view(view: ShellView): void {
    if (view === "add_organization" || view === "welcome") {
        add_organization_page.focus_address();
    } else if (view === "settings" && document.activeElement?.ariaCurrent !== "page") {
        // The user came from the menu, and not with the button in the rail.
        pane.querySelector("main")!.focus();
    }
}

// Lets a screen reader say what is wrong with the organization that the user just
// opened.
function focus_problem(): void {
    if (document.hasFocus() && document.activeElement === document.body) {
        pane.querySelector<HTMLElement>("main.is-problem")?.focus();
    }
}

// The page about a new problem gets the focus, and a screen reader then says what is
// wrong. It would begin twice if this also returned the title. But the focus stays
// on a control outside of that page, and if the page only changes.
function get_problem_announcement(organization: OrganizationSnapshot): string {
    const {organization_id} = organization;
    const title = connection_page.get_connection_problem_title(organization);
    if (title === "") {
        shown_problem = undefined;
        return "";
    }
    const is_same_page = shown_problem?.organization_id === organization_id;
    if (!is_same_page || shown_problem?.title !== title) {
        const {activeElement: focused} = document;
        const keeps_focus =
            is_same_page || (focused !== document.body && focused?.closest("main") === null);
        shown_problem = {organization_id, title, announcement: keeps_focus ? title : ""};
    }
    return shown_problem.announcement;
}

// The element with the focus can disappear, such as an organization in a list,
// or a button of the rail when the user hides that.
// Then the next thing to use gets the focus, and not the start of the page.
function keep_focus(change: () => void): void {
    const focused = document.activeElement;
    if (focused === null || focused === document.body) {
        change();
        return;
    }
    const item = focused.closest(".organizations li");
    const neighbors = [item?.nextElementSibling, item?.previousElementSibling];
    change();
    if (focused.isConnected && focused.closest("[hidden]") === null) {
        return;
    }
    if (pane.querySelector(".web-area") !== null) {
        // A page that just appeared already has the keyboard.
        if (web_area !== null) {
            const organization_id = last_snapshot?.active_organization_id;
            assert(organization_id !== undefined && organization_id !== null);
            actions.run_in_background(commands.activate_organization(organization_id));
        }
        return;
    }
    const next_button =
        neighbors.find((each) => each?.isConnected)?.querySelector<HTMLElement>("button") ??
        (item === null ? null : pane.querySelector<HTMLElement>(":scope .actions button"));
    (next_button ?? pane.querySelector<HTMLElement>("main"))?.focus();
}

// Screen readers say this when the user gets to this web view.
function get_window_title(snapshot: Snapshot): string {
    const active = organization_ui.get_active_organization(snapshot);
    if (snapshot.view === "settings") {
        return `Zulip - ${$t({defaultMessage: "Settings"})}`;
    }
    return snapshot.view === "add_organization" || active === undefined
        ? `Zulip - ${$t({defaultMessage: "Add organization"})}`
        : `Zulip - ${organization_ui.get_display_name(active)}`;
}

// Without the attribute, the system decides.
function show_theme({settings}: Snapshot): void {
    const {theme} = settings.settings;
    if (theme === "automatic") {
        delete document.documentElement.dataset["theme"];
    } else {
        document.documentElement.dataset["theme"] = theme;
    }
}

function render_page(snapshot: Snapshot): unknown {
    const {view} = snapshot;
    const active = organization_ui.get_active_organization(snapshot);
    if (view === "settings") {
        return settings_page.render_settings_page(snapshot);
    }
    if (view === "add_organization" || active === undefined) {
        return add_organization_page.render_add_organization_page(snapshot);
    }
    // Another organization gets new elements, so that its loading page also
    // appears only after a moment.
    return keyed(active.organization_id, render_organization_page(active, snapshot));
}

// What a screen reader says when it changes. It only notices a change inside an
// element that was already there, so all pages share this one.
function get_page_announcement(snapshot: Snapshot): string {
    const {view} = snapshot;
    const active = organization_ui.get_active_organization(snapshot);
    if (view === "organization" && active !== undefined) {
        return get_problem_announcement(active);
    }
    shown_problem = undefined;
    return view === "settings"
        ? settings_page.get_search_announcement(snapshot)
        : add_organization_page.get_add_organization_announcement();
}

function render_organization_page(
    organization: OrganizationSnapshot,
    snapshot: Snapshot,
): TemplateResult {
    const {connection} = organization;
    if (connection.type === "loading") {
        const time_left = connection_page.get_usual_loading_time_left(organization);
        if (time_left > 0) {
            countdown = setTimeout(draw, time_left);
        }
        return connection_page.render_loading_page(organization);
    }
    if (connection.type === "failed") {
        const {problem, next_attempt} = connection;
        if (problem === "unusable_enterprise_config") {
            return connection_page.render_unusable_enterprise_config_page(organization);
        }
        if (problem === "no_certificates") {
            return connection_page.render_no_certificates_page(organization);
        }
        // The app goes on with the old proxy, so another try can't help.
        const waits_for_restart =
            problem === "unreachable" && snapshot.needs_restart && navigator.onLine;
        if (problem === "proxy_unsupported" || waits_for_restart) {
            return connection_page.render_proxy_problem_page(organization, snapshot);
        }
        if (next_attempt !== null) {
            countdown = setTimeout(draw, 1000);
        }
        return connection_page.render_connection_problem_page(
            organization,
            problem,
            next_attempt,
            snapshot,
        );
    }
    return html`<div class="web-area"></div>`;
}

function follow_web_area(): void {
    const new_web_area = pane.querySelector(".web-area");
    if (new_web_area === web_area) {
        return;
    }
    web_area_observer.disconnect();
    web_area = new_web_area;
    if (web_area === null) {
        actions.run_in_background(commands.place_page(null, devicePixelRatio));
    } else {
        web_area_observer.observe(web_area);
    }
}

// The size in CSS pixels can stay the same, for example if the user moves the
// window to another monitor.
function follow_pixel_ratio(): void {
    matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener(
        "change",
        () => {
            follow_pixel_ratio();
            if (web_area !== null) {
                place_page();
            }
        },
        {once: true},
    );
}

function place_page(): void {
    assert(web_area !== null);
    const {top, right, bottom, left} = web_area.getBoundingClientRect();
    actions.run_in_background(
        commands.place_page(
            {
                top,
                right: window.innerWidth - right,
                bottom: window.innerHeight - bottom,
                left,
            },
            devicePixelRatio,
        ),
    );
}

function handle_keydown(event: KeyboardEvent): void {
    // A key that ends the input of a Chinese character, for example, isn't
    // for the app. WebKit says that only with this code.
    // eslint-disable-next-line @typescript-eslint/no-deprecated, unicorn/prefer-keyboard-event-key
    const is_composing = event.isComposing || event.keyCode === 229;
    if (is_area_key(event)) {
        event.preventDefault();
        switch_area();
        return;
    }
    if (event.key !== "Escape" || is_composing) {
        return;
    }
    if (shown_view === "settings") {
        settings_page.handle_escape();
    } else if (shown_view === "add_organization") {
        add_organization_page.close_add_organization_page();
    }
}

// The page of an organization takes the keyboard. Without this, the outline would
// stay around a control here, although the keys go to the page.
function leave_controls(): void {
    const {activeElement: focused} = document;
    if (web_area === null || !(focused instanceof HTMLElement) || focused === document.body) {
        return;
    }
    if (rail.is_menu_open_from_key()) {
        control_before_menu = focused;
    }
    focused.blur();
}

// On Linux, a menu takes the keyboard too. The user goes on in the list after it.
function return_from_menu(): void {
    if (web_area !== null) {
        control_before_menu?.focus({focusVisible: true});
    }
    control_before_menu = undefined;
}

// Moves the keyboard between the rail and what is beside it.
function switch_area(): void {
    const area = get_rail_or_notice();
    if (!area?.contains(document.activeElement)) {
        focus_area(area);
        return;
    }
    const main = pane.querySelector<HTMLElement>("main");
    if (main === null) {
        actions.run_in_background(commands.focus_page());
    } else {
        main.focus();
    }
}

// Without the rail, a notice can still have something to do.
function get_rail_or_notice(): Element | null {
    return document.querySelector(".rail:not([hidden])") ?? pane.querySelector(".notice");
}

// Returns whether the area has something to focus.
function focus_area(area: Element | null): boolean {
    const button =
        area?.querySelector<HTMLElement>('[aria-current="page"]') ?? area?.querySelector("button");
    button?.focus({focusVisible: true});
    return Boolean(button);
}

// The menu of the web view has items that make no sense here, such as Reload.
function handle_contextmenu(event: MouseEvent): void {
    if (!(event.target instanceof HTMLInputElement)) {
        event.preventDefault();
    }
}
