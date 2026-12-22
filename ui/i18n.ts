import {type MessageDescriptor, createIntl} from "@formatjs/intl";

const intl = createIntl({locale: "en"});

type Message = MessageDescriptor & {defaultMessage: string};
type Values = Record<string, string | number>;

const START_OF_VALUE = "\u{2068}";
const END_OF_VALUE = "\u{2069}";

// Tag every string that a user can see with this. A tool collects the tagged
// strings for the translators, so defaultMessage has to be a literal.
export function $t(descriptor: Message, values: Values = {}): string {
    return intl.formatMessage(with_id(descriptor), isolate(values));
}

function with_id(descriptor: Message): Message & {id: string} {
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
