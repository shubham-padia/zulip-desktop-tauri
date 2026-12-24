import {
    DEFAULT_INTL_CONFIG,
    type IntlConfig,
    IntlErrorCode,
    type MessageDescriptor,
    createIntl,
} from "@formatjs/intl";
import type {TemplateResult} from "lit-html";

import type {Translation} from "../generated/Translation.ts";

let intl = createIntl({locale: "en"});
let intl_with_elements = createIntl<TemplateResult>({locale: "en"});

type Message = MessageDescriptor & {defaultMessage: string};
type Values = Record<string, string | number>;

// Not every web view can tell the direction of a language.
const RIGHT_TO_LEFT = new Set(["ar", "bqi", "ckb", "dv", "fa", "he", "ps", "sd", "ug", "ur", "yi"]);

const START_OF_VALUE = "\u{2068}";
const END_OF_VALUE = "\u{2069}";

// The translations use the English strings as keys.
export function set_translation({locale, messages}: Translation): void {
    const config: Pick<IntlConfig, "locale" | "messages" | "onError"> = {
        locale,
        messages,
        onError(error) {
            // New strings stay in English until somebody translates them.
            if (error.code !== IntlErrorCode.MISSING_TRANSLATION) {
                DEFAULT_INTL_CONFIG.onError(error);
            }
        },
    };
    intl = createIntl(config);
    intl_with_elements = createIntl<TemplateResult>(config);
    document.documentElement.lang = locale;
    const is_right_to_left = RIGHT_TO_LEFT.has(new Intl.Locale(locale).language);
    document.documentElement.dir = is_right_to_left ? "rtl" : "ltr";
}

// People look for the name of a language in that language.
export function get_language_display_name(locale: string): string {
    switch (locale) {
        // Chromium only has English names for these, as in WebView2.
        case "be":
            return "Беларуская";
        case "bqi":
            return "Bakhtiari";
        case "cy":
            return "Cymraeg";
        case "eu":
            return "Euskara";
        case "gl":
            return "Galego";
        case "mn":
            return "Монгол";
        case "nn":
            return "Norsk nynorsk";
        case "si":
            return "සිංහල";

        // Each of these also has a translation for another country.
        case "en":
            locale = "en-US";
            break;
        case "pt":
            locale = "pt-BR";
            break;
    }

    let name: string | undefined;
    try {
        name = new Intl.DisplayNames([locale], {
            type: "language",
            languageDisplay: "standard",
        }).of(locale);
    } catch {
        // A code from the system or a file can be anything.
        return locale;
    }
    // Many languages write their name in lowercase in a sentence, but this goes
    // into a list.
    return (name ?? locale).replace(/^./u, (letter) => letter.toLocaleUpperCase(locale));
}

// Tag every string that a user can see with this. A tool collects the tagged
// strings for the translators, so defaultMessage has to be a literal.
export function $t(descriptor: Message, values: Values = {}): string {
    return intl.formatMessage(add_message_id(descriptor), isolate(values));
}

// For a sentence with elements in it. Each tag in the message, such as
// <z-link>text</z-link>, needs a function that makes the element.
export function $t_html(
    descriptor: Message,
    elements: Record<string, (content: (string | TemplateResult)[]) => TemplateResult>,
): unknown {
    return intl_with_elements.formatMessage(add_message_id(descriptor), elements);
}

function add_message_id(descriptor: Message): Message & {id: string} {
    return {...descriptor, id: descriptor.defaultMessage};
}

// A name in Arabic, for example, must not change the order of the words around
// it. These characters mark where it starts and ends.
function isolate(values: Values): Values {
    return Object.fromEntries(
        Object.entries(values).map(([name, value]) => [
            name,
            typeof value === "string" ? `${START_OF_VALUE}${value}${END_OF_VALUE}` : value,
        ]),
    );
}
