// The settings section for the proxy. The app follows a new proxy only after
// it starts again.

import {type TemplateResult, html, nothing} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";
import {live} from "lit-html/directives/live.js";

import type {EffectiveSettings} from "../../generated/EffectiveSettings.ts";
import type {ProxyMode} from "../../generated/ProxyMode.ts";
import type {ProxyProblem} from "../../generated/ProxyProblem.ts";
import type {Settings} from "../../generated/Settings.ts";
import type {Snapshot} from "../../generated/Snapshot.ts";
import * as actions from "../actions.ts";
import * as commands from "../commands.ts";
import * as errors from "../errors.ts";
import {$t} from "../i18n.ts";
import {get_platform} from "../platform.ts";
import {redraw} from "../redraw.ts";

import * as setting_rows from "./setting_rows.ts";
import type {Row, Section} from "./setting_rows.ts";
import {settings_state} from "./settings_state.ts";

type FieldName = "proxy_pac_url" | "proxy_rules" | "proxy_bypass";
type Field = {name: FieldName; label: string; placeholder: string};
type Values = Record<FieldName, string>;

const FIELD_NAMES: FieldName[] = ["proxy_pac_url", "proxy_rules", "proxy_bypass"];

// What the user has not saved yet.
let is_choosing_manual = false;
let is_saving = false;
let section_visit: number | undefined;
let draft: Partial<Values> = {};
let error: {name: FieldName; text: string} | undefined;

export function build_network_section(snapshot: Snapshot): Section {
    // What the user didn't save is gone when they come back.
    if (section_visit !== settings_state.section_visit) {
        section_visit = settings_state.section_visit;
        discard_changes();
    }
    const title = $t({defaultMessage: "Proxy"});
    const {settings, locked} = snapshot.settings;
    const is_left_to_user = is_proxy_left_to_user(snapshot.settings);
    // Nobody else may add to the proxy of an administrator.
    const is_fixed =
        !is_left_to_user &&
        [...FIELD_NAMES, "proxy_mode" as const].some((name) => locked.includes(name));
    const locked_names = is_fixed ? FIELD_NAMES : locked;
    const is_manual = settings.proxy_mode === "manual" || is_choosing_manual;
    const values = {...get_saved_values(settings), ...draft};
    const rows = [
        build_proxy_mode_row(snapshot, {is_fixed}),
        ...(is_manual
            ? get_fields().map((field) =>
                  build_field_row(field, values, {settings, locked: locked_names}),
              )
            : []),
    ];
    // The buttons belong to all of the fields, so a search finds all or none.
    const search_text = [
        ...Object.values(get_proxy_mode_names()),
        ...get_fields().map(({label}) => label),
    ].join(" ");
    return {
        section_id: "network",
        name: $t({defaultMessage: "Network"}),
        icon_name: "globe",
        groups: [
            {
                title,
                is_title_hidden: true,
                rows: rows.map((row) => ({...row, search_text})),
                footer: html`${
                    is_manual && !is_fixed
                        ? render_save_buttons(snapshot.settings, values)
                        : nothing
                }${snapshot.needs_restart ? render_restart_line() : nothing}`,
            },
        ],
    };
}

function get_saved_values({proxy_pac_url, proxy_rules, proxy_bypass}: Settings): Values {
    return {
        proxy_pac_url: proxy_pac_url ?? "",
        proxy_rules: proxy_rules ?? "",
        proxy_bypass,
    };
}

// Only what the web view of this system can do.
function get_fields(): Field[] {
    if (get_platform() === "macos") {
        return [
            {
                name: "proxy_rules",
                label: $t({defaultMessage: "Proxy server"}),
                placeholder: "http://proxy.example.com:8080",
            },
        ];
    }
    const pac_url: Field = {
        name: "proxy_pac_url",
        label: $t({defaultMessage: "PAC script"}),
        placeholder: "https://proxy.example.com/proxy.pac",
    };
    return [
        ...(get_platform() === "windows" ? [pac_url] : []),
        {
            name: "proxy_rules",
            label: $t({defaultMessage: "Proxy rules"}),
            placeholder: "proxy.example.com:8080",
        },
        {
            name: "proxy_bypass",
            label: $t({defaultMessage: "Addresses that skip the proxy"}),
            placeholder: "localhost, *.example.com",
        },
    ];
}

function is_offered(name: FieldName): boolean {
    return get_fields().some((field) => field.name === name);
}

// A setting that this system can't use would keep the others from working.
function get_values_to_save(values: Values): Values {
    const usable = (name: FieldName): string => (is_offered(name) ? values[name].trim() : "");
    return {
        proxy_pac_url: usable("proxy_pac_url"),
        proxy_rules: usable("proxy_rules"),
        proxy_bypass: usable("proxy_bypass"),
    };
}

function get_proxy_mode_names(): Record<ProxyMode, string> {
    return {
        direct: $t({defaultMessage: "No proxy"}),
        system: $t({defaultMessage: "Use system settings"}),
        manual: $t({defaultMessage: "Set up manually"}),
    };
}

function build_proxy_mode_row(
    {settings: {settings, locked}, proxy_problem}: Snapshot,
    {is_fixed}: {is_fixed: boolean},
): Row {
    const is_locked = is_fixed || locked.includes("proxy_mode");
    const label = $t({defaultMessage: "Proxy"});
    const mode = is_choosing_manual ? "manual" : settings.proxy_mode;
    const names = get_proxy_mode_names();
    const modes: ProxyMode[] =
        get_platform() === "macos" && mode !== "direct"
            ? ["system", "manual"]
            : ["direct", "system", "manual"];
    const has_address = settings.proxy_pac_url !== null || settings.proxy_rules !== null;
    let problem: string | undefined;
    if (is_proxy_left_to_user({settings, locked}) && !has_address) {
        problem = get_no_address_text();
    } else if (!is_choosing_manual && proxy_problem !== null) {
        problem = describe_proxy_problem(proxy_problem, {is_fixed});
    }
    const id = "setting-proxy_mode";
    return setting_rows.build_setting_row({
        id,
        label,
        error: problem,
        is_locked,
        is_field: true,
        control: setting_rows.render_picker({
            id,
            options: modes.map((value) => ({value, name: names[value]})),
            value: mode,
            is_disabled: is_locked,
            described_by: setting_rows.get_description_ids(id, {error: problem, is_locked}),
            on_choose(chosen) {
                choose_mode(chosen, settings.proxy_mode);
            },
        }),
    });
}

// An administrator can choose a manual proxy without saying which one. Any
// address of their own would lock all of the fields.
function is_proxy_left_to_user({settings, locked}: EffectiveSettings): boolean {
    return (
        settings.proxy_mode === "manual" &&
        locked.includes("proxy_mode") &&
        !(locked.includes("proxy_pac_url") && locked.includes("proxy_rules"))
    );
}

function get_no_address_text(): string {
    return get_platform() === "macos"
        ? $t({
              defaultMessage:
                  "Zulip uses this computer's proxy settings until you enter an address.",
          })
        : $t({defaultMessage: "Zulip connects without a proxy until you enter an address."});
}

function describe_proxy_problem(problem: ProxyProblem, {is_fixed}: {is_fixed: boolean}): string {
    const texts: Record<ProxyProblem, string> = {
        direct_unsupported: is_fixed
            ? $t({
                  defaultMessage:
                      "Zulip can't go around the system's proxy on macOS, so your organizations won't load.",
              })
            : $t({
                  defaultMessage:
                      "Zulip can't go around the system's proxy on macOS. Your organizations won't load until you choose another setting.",
              }),
        pac_unsupported: is_fixed
            ? $t({
                  defaultMessage:
                      "Zulip can't use a PAC script of its own on this system, so your organizations won't load.",
              })
            : $t({
                  defaultMessage:
                      "Zulip can't use a PAC script of its own on this system. Your organizations won't load until you use the system's settings or enter a proxy server.",
              }),
        no_usable_server: is_fixed
            ? $t({
                  defaultMessage:
                      "Zulip can't use this proxy server, so your organizations won't load.",
              })
            : $t({
                  defaultMessage:
                      "Zulip can't use this proxy server. Your organizations won't load until you enter another one, such as http://proxy.example.com:8080.",
              }),
        no_https_server: $t({
            defaultMessage:
                "These rules have no proxy server for https addresses. Zulip can't connect to those.",
        }),
        https_skips_server: $t({
            defaultMessage:
                "These rules have no proxy server for https addresses. Zulip connects to those without a proxy.",
        }),
        http_skips_server: $t({
            defaultMessage:
                "These rules have no proxy server for http addresses. Zulip connects to those without a proxy.",
        }),
        bypass_unsupported: $t({
            defaultMessage:
                "Some addresses can't skip the proxy on this system. Zulip uses the proxy for them too.",
        }),
    };
    return texts[problem];
}

// The manual settings count only once they are saved, because without a server
// nothing would load.
function choose_mode(mode: ProxyMode, saved_mode: ProxyMode): void {
    discard_changes();
    if (mode === "manual" || mode === saved_mode) {
        is_choosing_manual = mode !== saved_mode;
        redraw();
    } else {
        actions.change_setting("proxy_mode", mode);
    }
}

function build_field_row(
    {name, label, placeholder}: Field,
    values: Values,
    settings: EffectiveSettings,
): Row {
    const id = `setting-${name}`;
    const is_locked = settings.locked.includes(name);
    const is_unused =
        name !== "proxy_pac_url" &&
        is_offered("proxy_pac_url") &&
        values.proxy_pac_url.trim() !== "";
    const error_text = error?.name === name ? error.text : undefined;
    const hint = is_unused ? $t({defaultMessage: "Not used with a PAC script."}) : undefined;
    // The mode says that an administrator set the proxy.
    const described_by = [
        setting_rows.get_description_ids(id, {hint, error: error_text, is_locked: false}),
        is_locked ? "setting-proxy_mode-lock" : undefined,
    ]
        .filter((ids) => ids !== undefined)
        .join(" ");
    return setting_rows.build_setting_row({
        id,
        label,
        hint,
        error: error_text,
        is_off: is_locked || is_unused,
        is_field: true,
        control: html`<input
            class="field"
            type="text"
            dir="ltr"
            id=${id}
            placeholder=${placeholder}
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            .value=${live(values[name])}
            ?disabled=${is_locked || is_unused}
            aria-invalid=${ifDefined(error_text === undefined ? undefined : "true")}
            aria-describedby=${ifDefined(described_by === "" ? undefined : described_by)}
            @input=${({currentTarget: input}: Event) => {
                if (input instanceof HTMLInputElement) {
                    draft = {...draft, [name]: input.value};
                    error = undefined;
                    redraw();
                }
            }}
            @keydown=${({key}: KeyboardEvent) => {
                if (key === "Enter" && can_save(settings.settings, values)) {
                    void save_proxy(values, settings.locked);
                }
            }}
        />`,
    });
}

function can_save(settings: Settings, values: Values): boolean {
    const saved = get_saved_values(settings);
    const new_values = get_values_to_save(values);
    const has_server = new_values.proxy_pac_url !== "" || new_values.proxy_rules !== "";
    return (
        (is_choosing_manual && has_server) ||
        FIELD_NAMES.some((name) => new_values[name] !== saved[name])
    );
}

function has_draft(settings: Settings): boolean {
    const saved = get_saved_values(settings);
    return (
        is_choosing_manual ||
        FIELD_NAMES.some((name) => draft[name] !== undefined && draft[name] !== saved[name])
    );
}

function render_save_buttons(
    {settings, locked}: EffectiveSettings,
    values: Values,
): TemplateResult {
    return html`<div class="actions">
        <button
            type="button"
            class="button is-primary"
            aria-disabled=${ifDefined(can_save(settings, values) ? undefined : "true")}
            @click=${() => {
                if (can_save(settings, values)) {
                    void save_proxy(values, locked);
                }
            }}
        >
            ${$t({defaultMessage: "Save changes"})}</button
        >${
            has_draft(settings)
                ? html`<button
                      type="button"
                      class="button"
                      @click=${() => {
                          discard_changes();
                          redraw();
                          document
                              .querySelector<HTMLElement>('main [id^="setting-proxy_"]:enabled')
                              ?.focus();
                      }}
                  >
                      ${$t({defaultMessage: "Discard"})}
                  </button>`
                : nothing
        }
    </div>`;
}

function render_restart_line(): TemplateResult {
    return html`<div class="actions">
        <button
            type="button"
            class="button"
            @click=${() => {
                actions.run_in_background(commands.restart());
            }}
        >
            ${$t({defaultMessage: "Restart Zulip"})}</button
        ><span class="result" role="status"
            >${$t({defaultMessage: "Zulip uses your new proxy settings after it restarts."})}</span
        >
    </div>`;
}

function discard_changes(): void {
    is_choosing_manual = false;
    draft = {};
    error = undefined;
}

function show_error(name: FieldName, text: string): void {
    error = {name, text};
    redraw();
    document.querySelector<HTMLElement>(`#setting-${name}`)?.focus();
}

async function save_proxy(values: Values, locked: (keyof Settings)[]): Promise<void> {
    if (is_saving) {
        return;
    }
    const {proxy_pac_url, proxy_rules, proxy_bypass} = get_values_to_save(values);
    // If an administrator chose the mode, there is no proxy without an address.
    if (proxy_pac_url === "" && proxy_rules === "" && !locked.includes("proxy_mode")) {
        show_error("proxy_rules", get_missing_text());
        return;
    }
    const saved_draft = draft;
    is_saving = true;
    try {
        const changes = {
            proxy_mode: "manual",
            proxy_pac_url: proxy_pac_url === "" ? null : proxy_pac_url,
            proxy_rules: proxy_rules === "" ? null : proxy_rules,
            proxy_bypass,
        };
        await commands.change_settings(
            Object.fromEntries(
                Object.entries(changes).filter(([name]) => locked.every((each) => each !== name)),
            ),
        );
    } catch (save_error) {
        const name = FIELD_NAMES.find((each) => each === get_invalid_setting(save_error));
        if (name !== undefined) {
            show_error(name, get_invalid_text(name));
        }
        // The app shows any other error itself. What the user typed stays, so
        // that they can save it again.
        return;
    } finally {
        is_saving = false;
    }
    is_choosing_manual = false;
    // The user can go on typing before this is saved.
    const saved = new Map(Object.entries(saved_draft));
    draft = Object.fromEntries(
        Object.entries(draft).filter(([name, value]) => value !== saved.get(name)),
    );
    redraw();
}

function get_invalid_setting(error: unknown): string | undefined {
    return errors.is_command_error(error) && typeof error === "object" && "invalid_setting" in error
        ? error.invalid_setting
        : undefined;
}

function get_missing_text(): string {
    if (get_platform() === "macos") {
        return $t({defaultMessage: "Enter a proxy server."});
    }
    return get_platform() === "linux"
        ? $t({defaultMessage: "Enter proxy rules."})
        : $t({defaultMessage: "Enter a PAC script or proxy rules."});
}

function get_invalid_text(name: FieldName): string {
    const texts: Record<FieldName, string> = {
        proxy_pac_url: $t({
            defaultMessage: "Enter a web address, starting with http:// or https://.",
        }),
        proxy_rules: $t({
            defaultMessage: "Enter the address of a server, such as proxy.example.com:8080.",
        }),
        proxy_bypass: $t({
            defaultMessage:
                "Enter addresses with commas between them, such as localhost, *.example.com.",
        }),
    };
    return texts[name];
}
