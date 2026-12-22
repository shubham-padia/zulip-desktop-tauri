import {html, nothing} from "lit-html";
import {ifDefined} from "lit-html/directives/if-defined.js";

import type {EffectiveSettings} from "../../generated/EffectiveSettings.ts";
import {change_setting, run} from "../actions.ts";
import * as commands from "../commands.ts";
import {$t} from "../i18n.ts";

import {Answer} from "./answer.ts";
import {type Row, type Section, description_ids, setting_row} from "./rows.ts";
import {settings_state} from "./state.ts";

const is_css_file_missing = new Answer(async () => commands.is_custom_css_file_missing());

export function advanced_section(settings: EffectiveSettings): Section {
    return {
        section_id: "advanced",
        name: $t({defaultMessage: "Advanced"}),
        icon_name: "wrench",
        groups: [{title: $t({defaultMessage: "Custom CSS"}), rows: [custom_css_row(settings)]}],
    };
}

async function choose_css_file(): Promise<void> {
    await commands.choose_custom_css_file();
    // The user can choose the same file again, once it is back.
    is_css_file_missing.ask_again();
}

function custom_css_row({settings: {custom_css_file}, locked}: EffectiveSettings): Row {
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
    return setting_row({
        id,
        label: $t({defaultMessage: "CSS file for all organizations"}),
        error,
        is_locked,
        control: html`<span class="path"
                ><bdi>${custom_css_file ?? $t({defaultMessage: "No file"})}</bdi></span
            ><button
                type="button"
                class="button"
                id=${id}
                aria-label=${ifDefined(
                    has_file ? $t({defaultMessage: "Change the CSS file"}) : undefined,
                )}
                aria-describedby=${ifDefined(description_ids(id, {error, is_locked}))}
                ?disabled=${is_locked}
                @click=${() => {
                    run(choose_css_file());
                }}
            >
                ${has_file ? $t({defaultMessage: "Change"}) : $t({defaultMessage: "Choose file"})}</button
            >${
                has_file
                    ? html`<button
                          type="button"
                          class="button"
                          aria-label=${$t({defaultMessage: "Remove the CSS file"})}
                          ?disabled=${is_locked}
                          @click=${() => {
                              change_setting("custom_css_file", null);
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
