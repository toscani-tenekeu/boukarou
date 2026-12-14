//! Port of `server/i18n.ts`: French versions of the API's error messages. The interface asks for them with
//! the `x-lang: fr` header.

use std::sync::LazyLock;

use regex::Regex;

const EXACT: &[(&str, &str)] = &[
    (
        "A container with that name already exists on this host.",
        "Un conteneur porte déjà ce nom sur ce serveur.",
    ),
    ("A snapshot with that name already exists.", "Un instantané porte déjà ce nom."),
    ("Choose an operating system.", "Choisissez un système d’exploitation."),
    (
        "Disk can only grow. Shrinking could destroy data.",
        "Le disque peut seulement grandir. Le réduire pourrait détruire des données.",
    ),
    ("Disk must be at least 1 GB.", "Le disque doit faire au moins 1 Go."),
    ("Domain not found.", "Domaine introuvable."),
    (
        "Enter a valid domain name, for example app.example.com.",
        "Saisissez un nom de domaine valide, par exemple app.example.com.",
    ),
    (
        "Enter a valid email or leave it empty.",
        "Saisissez un e-mail valide ou laissez vide.",
    ),
    ("Enter an IP address or host name.", "Saisissez une adresse IP ou un nom d’hôte."),
    ("Invalid image list.", "Liste de systèmes invalide."),
    ("Invalid snapshot.", "Instantané invalide."),
    ("Memory must be at least 128 MB.", "La mémoire doit faire au moins 128 Mo."),
    (
        "No SSH port is left in the configured range. Ask the administrator to widen it.",
        "Plus aucun port SSH libre dans la plage configurée. Demandez à l’administrateur de l’élargir.",
    ),
    (
        "Only a failed container can be retried.",
        "Seul un conteneur en échec peut être relancé.",
    ),
    (
        "Only the owner can reveal this password.",
        "Seul le propriétaire peut afficher ce mot de passe.",
    ),
    ("Port must be between 1 and 65535.", "Le port doit être compris entre 1 et 65535."),
    (
        "Reset the administrator password on the server: sudo boukarou reset-admin-password",
        "Réinitialisez le mot de passe administrateur sur le serveur : sudo boukarou reset-admin-password",
    ),
    (
        "Snapshot names use letters, digits, dots, dashes or underscores.",
        "Le nom d’un instantané utilise lettres, chiffres, points, tirets ou tirets bas.",
    ),
    ("Start the container first.", "Démarrez d’abord le conteneur."),
    ("That SSH public key is not valid.", "Cette clé publique SSH n’est pas valide."),
    (
        "That code is not valid. Check the time on your phone.",
        "Ce code n’est pas valide. Vérifiez l’heure de votre téléphone.",
    ),
    ("That code is not valid.", "Ce code n’est pas valide."),
    ("That name is already taken.", "Ce nom est déjà pris."),
    ("That username is taken.", "Ce nom d’utilisateur est déjà pris."),
    (
        "The SSH port range must be within 1024–65535.",
        "La plage de ports SSH doit être comprise entre 1024 et 65535.",
    ),
    (
        "The administrator account cannot be deleted.",
        "Le compte administrateur ne peut pas être supprimé.",
    ),
    (
        "The administrator account is always enabled and unlimited.",
        "Le compte administrateur est toujours actif et illimité.",
    ),
    (
        "The administrator password can only be changed on the server: sudo boukarou reset-admin-password",
        "Le mot de passe administrateur ne se change que sur le serveur : sudo boukarou reset-admin-password",
    ),
    (
        "The container did not get a network address in time.",
        "Le conteneur n’a pas obtenu d’adresse réseau à temps.",
    ),
    (
        "The container has no private address yet.",
        "Le conteneur n’a pas encore d’adresse privée.",
    ),
    ("The container is busy.", "Le conteneur est occupé."),
    (
        "The server's public IPv4 address is not known.",
        "L’adresse IPv4 publique du serveur est inconnue.",
    ),
    (
        "This account is disabled. Contact the administrator.",
        "Ce compte est désactivé. Contactez l’administrateur.",
    ),
    (
        "Too many attempts. Wait 15 minutes and try again.",
        "Trop de tentatives. Patientez 15 minutes puis réessayez.",
    ),
    ("Two-factor sign-in is already on.", "La double authentification est déjà activée."),
    ("Type the container name to confirm.", "Tapez le nom du conteneur pour confirmer."),
    ("Type the username to confirm.", "Tapez le nom d’utilisateur pour confirmer."),
    ("Unknown action.", "Action inconnue."),
    (
        "Use 3–32 lowercase letters, digits or hyphens, starting with a letter.",
        "Utilisez 3 à 32 minuscules, chiffres ou tirets, en commençant par une lettre.",
    ),
    ("Use at least 10 characters.", "Utilisez au moins 10 caractères."),
    ("User not found.", "Utilisateur introuvable."),
    (
        "Usernames are 3–32 characters: lowercase letters, digits, dot, dash or underscore, starting with a letter.",
        "Un nom d’utilisateur fait 3 à 32 caractères : minuscules, chiffres, point, tiret ou tiret bas, et commence par une lettre.",
    ),
    (
        "Wait for the current operation to finish.",
        "Attendez la fin de l’opération en cours.",
    ),
    ("Wrong username or password.", "Nom d’utilisateur ou mot de passe incorrect."),
    ("Your current password is not correct.", "Votre mot de passe actuel est incorrect."),
    ("Your password is not correct.", "Votre mot de passe est incorrect."),
    ("Your sign-in expired. Start again.", "Votre connexion a expiré. Recommencez."),
    (
        "Another container was created at the same moment. Try again.",
        "Un autre conteneur a été créé au même moment. Réessayez.",
    ),
    (
        "vCPU must be a whole number from 1.",
        "Le nombre de vCPU doit être un entier à partir de 1.",
    ),
    ("Please sign in.", "Veuillez vous connecter."),
    ("Choose a new password first.", "Choisissez d’abord un nouveau mot de passe."),
    ("Container not found.", "Conteneur introuvable."),
    ("Not found.", "Introuvable."),
    ("Something went wrong on the server.", "Une erreur est survenue sur le serveur."),
    (
        "The administrator has not set the server's public address yet.",
        "L’administrateur n’a pas encore indiqué l’adresse publique du serveur.",
    ),
    (
        "nginx and certbot are not installed on the host.",
        "nginx et certbot ne sont pas installés sur le serveur.",
    ),
    ("Missing request header.", "En-tête de requête manquant."),
    ("Request too large.", "Requête trop volumineuse."),
    ("Invalid JSON.", "JSON invalide."),
];

/// Patterns, with their replacement (`$1` is the first group, as in `String.replace`).
const PATTERNS: &[(&str, &str)] = &[
    (r"^(.+) is already served by this host\.$", "$1 est déjà servi par ce serveur."),
    (r"^(.+) is already attached\.$", "$1 est déjà rattaché."),
    (r"^(.+) is reserved\.$", "$1 est réservé."),
    (
        r"^Another operation is running \((.+)\)\. Try again in a moment\.$",
        "Une autre opération est en cours ($1). Réessayez dans un instant.",
    ),
    (
        r"^Create an A record for (.+) pointing to (.+), wait for it to propagate, then try again\.$",
        "Créez un enregistrement A pour $1 pointant vers $2, attendez la propagation puis réessayez.",
    ),
    (r"^Invalid (?:default|value) for (.+)\.$", "Valeur invalide pour $1."),
    (r"^The container is (.+)\.$", "Le conteneur est dans l’état « $1 »."),
    (
        r"^This exceeds your vCPU limit \(([0-9]+) used of ([0-9]+)\)\.$",
        "Cela dépasse votre limite de vCPU ($1 utilisés sur $2).",
    ),
    (
        r"^This exceeds your memory \(MB\) limit \(([0-9]+) used of ([0-9]+)\)\.$",
        "Cela dépasse votre limite de mémoire ($1 Mo utilisés sur $2).",
    ),
    (
        r"^This exceeds your disk \(GB\) limit \(([0-9]+) used of ([0-9]+)\)\.$",
        "Cela dépasse votre limite de disque ($1 Go utilisés sur $2).",
    ),
    (
        r"^This exceeds your instance limit \(([0-9]+) used of ([0-9]+)\)\.$",
        "Cela dépasse votre limite de conteneurs ($1 sur $2).",
    ),
    (
        r"^You can keep ([0-9]+) snapshot\(s\) per container\. Delete one first\.$",
        "Vous pouvez garder $1 instantané(s) par conteneur. Supprimez-en un d’abord.",
    ),
    (
        r"^Your account allows ([0-9]+) domain\(s\)\.$",
        "Votre compte autorise $1 domaine(s).",
    ),
];

static COMPILED: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    PATTERNS
        .iter()
        .map(|(re, out)| (Regex::new(re).expect("i18n pattern"), *out))
        .collect()
});

/// The message in the language asked for. Only French is known; anything else is passed through.
pub fn translate(message: Option<&str>, lang: Option<&str>) -> Option<String> {
    let message = message?;
    Some(translate_str(message, lang))
}

/// [`translate`] for a message that is always there.
pub fn translate_str(message: &str, lang: Option<&str>) -> String {
    if lang != Some("fr") || message.is_empty() {
        return message.to_string();
    }
    if let Some((_, fr)) = EXACT.iter().find(|(en, _)| *en == message) {
        return fr.to_string();
    }
    for (re, out) in COMPILED.iter() {
        if re.is_match(message) {
            return re.replace(message, *out).into_owned();
        }
    }
    message.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every literal message the server can answer with, read from the source (like i18n.test.ts).
    fn literal_messages() -> Vec<String> {
        let re = Regex::new(r#"(?:HttpError::new\(\s*|fail\(\s*&ctx,\s*)\d+,\s*"((?:\\.|[^"\\])*)""#).unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut out = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                for m in re.captures_iter(&source) {
                    out.insert(m[1].replace("\\\"", "\"").replace("\\'", "'"));
                }
            }
        }
        out.into_iter().collect()
    }

    #[test]
    fn every_literal_message_has_a_french_version() {
        let messages = literal_messages();
        assert!(messages.len() > 30, "found only {}", messages.len());
        assert!(messages.iter().any(|m| m == "Wrong username or password."));
        for m in &messages {
            assert_ne!(translate_str(m, Some("fr")), *m, "{m:?} has no French version");
        }
    }

    #[test]
    fn templated_messages() {
        for (en, fr) in [
            (
                "This exceeds your vCPU limit (2 used of 2).",
                "Cela dépasse votre limite de vCPU (2 utilisés sur 2).",
            ),
            (
                "This exceeds your instance limit (1 used of 1).",
                "Cela dépasse votre limite de conteneurs (1 sur 1).",
            ),
            (
                "This exceeds your memory (MB) limit (512 used of 1024).",
                "Cela dépasse votre limite de mémoire (512 Mo utilisés sur 1024).",
            ),
            (
                "This exceeds your disk (GB) limit (5 used of 10).",
                "Cela dépasse votre limite de disque (5 Go utilisés sur 10).",
            ),
            (
                "You can keep 1 snapshot(s) per container. Delete one first.",
                "Vous pouvez garder 1 instantané(s) par conteneur. Supprimez-en un d’abord.",
            ),
            (
                "Another operation is running (snapshot). Try again in a moment.",
                "Une autre opération est en cours (snapshot). Réessayez dans un instant.",
            ),
            ("The container is stopped.", "Le conteneur est dans l’état « stopped »."),
            ("Invalid value for max_cpu.", "Valeur invalide pour max_cpu."),
            ("Invalid default for max_cpu.", "Valeur invalide pour max_cpu."),
            ("app.example.com is reserved.", "app.example.com est réservé."),
            ("Your account allows 2 domain(s).", "Votre compte autorise 2 domaine(s)."),
            (
                "Create an A record for a.example pointing to 1.2.3.4, wait for it to propagate, then try again.",
                "Créez un enregistrement A pour a.example pointant vers 1.2.3.4, attendez la propagation puis réessayez.",
            ),
        ] {
            assert_eq!(translate_str(en, Some("fr")), fr);
        }
    }

    #[test]
    fn english_and_unknown_languages_are_passed_through() {
        assert_eq!(translate_str("Wrong username or password.", None), "Wrong username or password.");
        assert_eq!(
            translate_str("Wrong username or password.", Some("de")),
            "Wrong username or password."
        );
        assert_eq!(translate_str("Some LXD error", Some("fr")), "Some LXD error");
        assert_eq!(translate(None, Some("fr")), None);
        assert_eq!(
            translate_str("Wrong username or password.", Some("fr")),
            "Nom d’utilisateur ou mot de passe incorrect."
        );
    }
}
