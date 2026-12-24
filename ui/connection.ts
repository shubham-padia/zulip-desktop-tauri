// What to say about the connection of an organization.

import type {CertificateProblem} from "../generated/CertificateProblem.ts";
import type {Connection} from "../generated/Connection.ts";
import type {ConnectionProblem} from "../generated/ConnectionProblem.ts";

import {$t} from "./i18n.ts";

// `description` follows the name of an organization, and `title` stands alone.
export type ConnectionMark = {description: string; title: string};

// The mark beside an organization, or null if there is nothing to say.
export function get_connection_mark(connection: Connection): ConnectionMark | null {
    if (connection.type === "failed") {
        return get_problem_mark(connection.problem);
    }
    if (connection.type === "logged_out") {
        return {
            description: $t({defaultMessage: "logged out"}),
            title: $t({defaultMessage: "Logged out"}),
        };
    }
    return null;
}

function get_problem_mark(problem: ConnectionProblem): ConnectionMark {
    switch (problem) {
        case "unreachable":
            return get_cannot_connect_mark();
        case "server_error":
            return {
                description: $t({defaultMessage: "server error"}),
                title: $t({defaultMessage: "Server error"}),
            };
        case "crashed":
            return {
                description: $t({defaultMessage: "stopped working"}),
                title: $t({defaultMessage: "Stopped working"}),
            };
        case "unresponsive":
            return {
                description: $t({defaultMessage: "not responding"}),
                title: $t({defaultMessage: "Not responding"}),
            };
        case "proxy_unsupported":
            return {
                description: $t({defaultMessage: "proxy problem"}),
                title: $t({defaultMessage: "Proxy problem"}),
            };
        case "unusable_enterprise_config":
            return get_cannot_connect_mark();
        default:
            if (typeof problem === "object" && "login_site" in problem) {
                return get_cannot_connect_mark();
            }
            return {
                description: $t({defaultMessage: "certificate problem"}),
                title: $t({defaultMessage: "Certificate problem"}),
            };
    }
}

function get_cannot_connect_mark(): ConnectionMark {
    return {
        description: $t({defaultMessage: "can't connect"}),
        title: $t({defaultMessage: "Can't connect"}),
    };
}

export function get_certificate_reason(problem: CertificateProblem): string | null {
    const reasons: Record<CertificateProblem, string | null> = {
        expired: $t({defaultMessage: "The certificate has expired."}),
        not_yet_valid: $t({defaultMessage: "The certificate isn't valid yet."}),
        wrong_address: $t({defaultMessage: "The certificate is for another address."}),
        unknown_issuer: $t({
            defaultMessage: "The certificate doesn't come from a trusted authority.",
        }),
        revoked: $t({defaultMessage: "The certificate has been revoked."}),
        other: null,
    };
    return reasons[problem];
}
