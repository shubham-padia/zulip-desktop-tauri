import {html, nothing} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";

import type {EffectiveSettings} from "../../generated/EffectiveSettings.ts";
import * as actions from "../actions.ts";
import * as commands from "../commands.ts";
import {$t} from "../i18n.ts";
import {redraw} from "../redraw.ts";

import {Answer} from "./answer.ts";
import * as setting_rows from "./setting_rows.ts";
import type {Row, Section} from "./setting_rows.ts";
import {settings_state} from "./settings_state.ts";

let logs_status: "none" | "saving" | "saved" | "failed" = "none";
let logs_visit: number | undefined;

const is_css_file_missing = new Answer(async () => commands.is_custom_css_file_missing());

export function build_advanced_section(settings: EffectiveSettings): Section {
    return {
        section_id: "advanced",
        name: $t({defaultMessage: "Advanced"}),
        icon_name: "wrench",
        groups: [
            {title: $t({defaultMessage: "Custom CSS"}), rows: [build_custom_css_row(settings)]},
            {title: $t({defaultMessage: "Troubleshooting"}), rows: [build_logs_row()]},
            {title: $t({defaultMessage: "Reset"}), rows: [build_reset_row()]},
        ],
    };
}

async function choose_custom_css_file(): Promise<void> {
    await commands.choose_custom_css_file();
    // The user can choose the same file again, once it is back.
    is_css_file_missing.ask_again();
}

function build_custom_css_row({settings: {custom_css_file}, locked}: EffectiveSettings): Row {
    const id = "setting-custom_css_file";
    const is_locked = locked.includes("custom_css_file");
    const has_file = custom_css_file !== null;
    // The file can come and go, which no snapshot tells.
    const is_missing = is_css_file_missing.get(
        JSON.stringify([settings_state.visit, custom_css_file]),
    );
    const error =
        has_file && is_missing === true
            ? $t({defaultMessage: "Zulip can't read this file, so its styles aren't applied."})
            : undefined;
    return setting_rows.build_setting_row({
        id,
        label: $t({defaultMessage: "CSS file for all organizations"}),
        error,
        is_locked,
        control: html`<span class="path" id="${id}-path"
                ><bdi>${custom_css_file ?? $t({defaultMessage: "No file"})}</bdi></span
            ><button
                type="button"
                class="button"
                id=${id}
                aria-label=${ifDefined(
                    has_file ? $t({defaultMessage: "Change the CSS file"}) : undefined,
                )}
                aria-describedby=${ifDefined(setting_rows.get_description_ids(id, {error, has_path: true, is_locked}))}
                ?disabled=${is_locked}
                @click=${() => {
                    actions.run_in_background(choose_custom_css_file());
                }}
            >
                ${has_file ? $t({defaultMessage: "Change"}) : $t({defaultMessage: "Select file"})}</button
            >${
                has_file
                    ? html`<button
                          type="button"
                          class="button"
                          aria-label=${$t({defaultMessage: "Remove the CSS file"})}
                          ?disabled=${is_locked}
                          @click=${() => {
                              actions.change_setting("custom_css_file", null);
                              // This button is gone now.
                              document.querySelector<HTMLElement>(`#${id}`)?.focus();
                          }}
                      >
                          ${$t({defaultMessage: "Remove"})}
                      </button>`
                    : nothing
            }`,
    });
}

function build_logs_row(): Row {
    // The result is old news when the user comes back.
    if (logs_visit !== settings_state.section_visit && logs_status !== "saving") {
        logs_visit = settings_state.section_visit;
        logs_status = "none";
    }
    const id = "save-logs";
    const hint = $t({
        defaultMessage:
            "Saves a zip file to your downloads folder. It includes your organizations' addresses and your app settings.",
    });
    const texts = {
        none: "",
        saving: $t({defaultMessage: "Saving…"}),
        saved: $t({defaultMessage: "Saved to your downloads folder."}),
        failed: $t({
            defaultMessage: "Couldn't save the logs. Check that your disk isn't full.",
        }),
    };
    return setting_rows.build_setting_row({
        id,
        label: $t({defaultMessage: "App logs"}),
        hint,
        control: html`<button
                type="button"
                class="button"
                aria-disabled=${ifDefined(logs_status === "saving" ? "true" : undefined)}
                aria-describedby=${ifDefined(setting_rows.get_description_ids(id, {hint, is_locked: false}))}
                @click=${() => {
                    if (logs_status === "saved") {
                        logs_status = "none";
                        actions.run_in_background(commands.show_saved_logs());
                        redraw();
                    } else if (logs_status !== "saving") {
                        void save_logs();
                    }
                }}
            >
                ${
                    logs_status === "saved"
                        ? $t({defaultMessage: "Show in folder"})
                        : $t({defaultMessage: "Save logs"})
                }</button
            >${setting_rows.render_result_text(texts[logs_status], {is_failed: logs_status === "failed"})}`,
    });
}

async function save_logs(): Promise<void> {
    logs_status = "saving";
    redraw();
    try {
        logs_status = (await commands.save_logs()) ? "saved" : "failed";
    } catch (error) {
        console.error(error);
        logs_status = "failed";
    }
    redraw();
}

function build_reset_row(): Row {
    const id = "reset-app";
    const hint = $t({
        defaultMessage:
            "Removes all organizations and settings from this computer. Your Zulip accounts aren't affected.",
    });
    return setting_rows.build_setting_row({
        id,
        label: $t({defaultMessage: "Reset the app"}),
        hint,
        control: html`<button
            type="button"
            class="button is-danger"
            aria-describedby=${ifDefined(setting_rows.get_description_ids(id, {hint, is_locked: false}))}
            @click=${() => {
                actions.run_in_background(commands.reset_app());
            }}
        >
            ${$t({defaultMessage: "Reset app"})}
        </button>`,
    });
}
