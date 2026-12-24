import {type TemplateResult, html} from "lit-html";

// The icons of design/icons.css.
export type IconName =
    | "arrow-left"
    | "chevron-down"
    | "close"
    | "exclamation-circle"
    | "gear"
    | "inherit"
    | "loader-circle"
    | "log-in"
    | "mute"
    | "plus"
    | "rotate-cw";

export function render_icon(name: IconName, {is_spinning = false} = {}): TemplateResult {
    return html`<i class="zi zi-${name} ${is_spinning ? "spin" : ""}" aria-hidden="true"></i>`;
}
