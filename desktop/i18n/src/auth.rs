//! Signing in and the screens around it (screens/auth, the invite page,
//! "not found"), plus the copy for API error and field codes that every
//! form shows: `error_<code>` and `field_*` (web/src/i18n/catalogs/auth.ts).

use crate::intl::{Unit, format_relative};
use crate::{Locale, get, plural};

crate::strings! {
    // Form-level API error codes (rules.rs `error_message`).
    error_invalid_credentials = "E-Mail oder Passwort ist falsch." | "Wrong email or password.";
    error_theme_conflict = "Auf einem anderen Gerät geändert." | "Changed on another device.";
    error_email_taken = "Diese E-Mail-Adresse ist schon registriert."
        | "This email address is already registered.";
    error_email_unverified = "Bestätige zuerst deine E-Mail-Adresse. Ein neuer Link ist unterwegs."
        | "Confirm your email address first. A new link is on its way.";
    error_token_invalid = "Dieser Link ist abgelaufen oder wurde schon benutzt."
        | "This link has expired or has already been used.";
    error_unauthenticated = "Bitte melde dich erneut an." | "Please sign in again.";
    error_csrf_invalid = "Versuche es noch einmal." | "Please try again.";
    error_insecure_transport = "Öffne Gelabber mit https://." | "Open Gelabber with https://.";
    error_forbidden = "Dafür fehlt dir die Berechtigung." | "You don’t have permission for that.";
    error_not_found = "Das gibt es nicht (mehr)." | "That doesn’t exist (any more).";
    error_invite_invalid = "Diese Einladung ist abgelaufen oder aufgebraucht."
        | "This invite has expired or been used up.";
    /// Whatever the reason: the server tells none (GEL-142).
    error_template_invalid = "Dieser Vorlagenlink funktioniert nicht."
        | "This template link does not work.";
    error_banned = "Du bist auf diesem Server gesperrt." | "You are banned from this server.";
    error_rate_limited = "Zu viele Anfragen. Warte kurz." | "Too many requests. Wait a moment.";
    error_quota_exceeded = "Tageslimit für Uploads erreicht." | "Daily upload limit reached.";
    error_upstream_unavailable = "GIFs gehen gerade nicht. Versuche es später."
        | "GIFs aren’t working right now. Try again later.";
    error_upstream_quota = "GIFs gehen gerade nicht. Versuche es später."
        | "GIFs aren’t working right now. Try again later.";
    error_validation_failed = "Bitte die markierten Felder prüfen."
        | "Please check the highlighted fields.";
    error_timeout = "Gelabber antwortet nicht." | "Gelabber isn’t responding.";
    error_network = "Keine Verbindung zu Gelabber." | "No connection to Gelabber.";
    error_internal = "Etwas ist schiefgelaufen." | "Something went wrong.";
    // The button next to a server fault's reference (GEL-216).
    error_copy_reference = "Referenz kopieren" | "Copy reference";

    // Field names inside field messages (rules.rs `field_label`).
    field_label_email = "E-Mail-Adresse" | "Email address";
    field_label_password = "Passwort" | "Password";
    field_label_current_password = "Aktuelles Passwort" | "Current password";
    field_label_code = "Code" | "Code";
    field_label_name = "Name" | "Name";
    field_label_username = "Benutzername" | "Username";
    field_label_avatar_url = "Avatar-URL" | "Avatar URL";
    field_label_bio = "Über mich" | "About me";
    field_label_pronouns = "Pronomen" | "Pronouns";
    field_label_status_text = "Statustext" | "Status text";
    field_label_status_emoji = "Status-Emoji" | "Status emoji";
    field_label_status_until = "Status entfernen" | "Remove status";
    field_label_accent_color = "Akzentfarbe" | "Accent colour";
    field_label_banner_color = "Bannerfarbe" | "Banner colour";
    field_label_banner_url = "Banner" | "Banner";
    field_label_avatar_decoration = "Avatar-Rahmen" | "Avatar frame";
    field_label_profile_effect = "Effekt" | "Effect";
    field_label_card_frame = "Kartenrahmen" | "Card frame";
    field_label_card_tinted = "Karte einfärben" | "Colour my card";
    field_label_kind = "Kanaltyp" | "Channel type";
    field_label_category_id = "Kategorie" | "Category";
    field_label_member_permissions = "Rechte" | "Permissions";
    field_label_max_uses = "Wie oft nutzbar" | "How many uses";
    field_label_expires_in_hours = "Läuft ab nach" | "Expires after";
    field_label_content = "Nachricht" | "Message";
    field_label_filename = "Dateiname" | "File name";
    field_label_content_type = "Dateityp" | "File type";
    field_label_size = "Datei" | "File";
    field_label_attachment_ids = "Anhang" | "Attachment";
    field_label_gif = "GIF" | "GIF";
    field_label_q = "Suche" | "Search";
    field_label_token = "Link" | "Link";
    field_label_color = "Farbe" | "Colour";
    field_label_roles = "Rollen" | "Roles";
    field_label_role_ids = "Zugriff" | "Access";
    field_label_details = "Details" | "Details";
    field_label_reason = "Grund" | "Reason";
    field_label_description = "Beschreibung" | "Description";
    field_label_language = "Sprache" | "Language";
    field_label_note = "Notiz" | "Note";
    field_label_expires_in_days = "Gültig" | "Valid for";

    // Fields no form shows: what failed, not the field (GEL-216).
    field_error_list = "Liste nicht geladen." | "List not loaded.";
    field_error_person = "Diese Person wurde nicht gefunden." | "This person could not be found.";
    field_error_request = "Die Anfrage war ungültig." | "The request was not valid.";

    // Field codes without a parameter (rules.rs `field_message`).
    field_error_file_empty = "Die Datei ist leer." | "The file is empty.";
    field_error_file_too_large_for_server = "Die Datei ist größer als erlaubt."
        | "The file is larger than this server allows.";
    field_error_too_many_files = "Höchstens 10 Dateien pro Nachricht."
        | "At most 10 files per message.";
    field_error_too_many_pixels = "Bild zu groß, höchstens 64 Megapixel."
        | "Image too large, 64 megapixels at most.";
    field_error_too_large_for_server = "Alle Dateien zusammen sind größer als erlaubt."
        | "All files together are larger than this server allows.";
    field_error_mismatch = "Der Inhalt der Datei passt nicht zu ihrem Typ."
        | "The file’s content doesn’t match its type.";
    field_error_taken = "Diese E-Mail-Adresse ist schon registriert."
        | "This email address is already registered.";
    field_error_wrong = "Das Passwort stimmt nicht." | "The password is wrong.";
    field_error_code_wrong = "Der Code stimmt nicht." | "The code is wrong.";
    field_error_code_used = "Diesen Code hast du schon benutzt. Warte auf den nächsten."
        | "You have already used this code. Wait for the next one.";
    // The code of a device waiting for approval (GEL-266).
    field_error_device_code_invalid = "Ein Code hat 8 Zeichen, zum Beispiel ABCD-2345."
        | "A code has 8 characters, for example ABCD-2345.";
    field_error_device_code_wrong = "Diesen Code gibt es nicht oder er ist abgelaufen."
        | "This code does not exist or has expired.";
    field_error_stale = "Bild woanders geändert. Öffne die Seite neu."
        | "Image changed elsewhere. Open the page again.";
    /// Rules of a round the owner has replaced since (GEL-160).
    field_error_rules_outdated = "Die Regeln gelten neu. Lies und akzeptiere sie noch einmal."
        | "The rules apply anew. Read and accept them once more.";
    field_error_exclusive = "Ein GIF wird ohne Dateien gesendet." | "A GIF is sent without files.";
    field_error_unavailable = "GIFs sind hier nicht eingerichtet."
        | "GIFs aren’t set up on this server.";
    field_error_not_editable = "Ein GIF lässt sich nicht bearbeiten." | "A GIF can’t be edited.";
    field_error_email_invalid = "Das sieht nicht wie eine E-Mail-Adresse aus."
        | "That doesn’t look like an email address.";
    /// A new address that is the account's own already (GEL-273).
    field_error_email_unchanged = "Das ist schon deine E-Mail-Adresse."
        | "That is already your email address.";
    field_error_avatar_url_invalid = "Bitte eine vollständige https-URL angeben."
        | "Please enter a full https URL.";
    field_error_color_invalid = "Zum Beispiel #e3a13c." | "For example #e3a13c.";
    field_error_bio_invalid = "Nur Text und Zeilenumbrüche." | "Only text and line breaks.";
    field_error_line_invalid = "Nur eine Zeile Text." | "Only one line of text.";
    field_error_content_type_invalid = "Dieser Dateityp ist nicht erlaubt."
        | "This file type isn’t allowed.";
    field_error_role_name_taken = "Diesen Namen hat schon eine Rolle."
        | "A role already has this name.";
    // A display name ending in "(Operator)" (GEL-191): only the operators'
    // official messages carry it.
    field_error_name_reserved = "Namen, die auf „(Operator)“ enden, sind den Betreibern vorbehalten."
        | "Names ending in “(Operator)” are reserved for the operators.";
    field_error_too_many_roles = "Ein Server hat höchstens 50 Rollen."
        | "A server has at most 50 roles.";
    /// A server saved as a template link (GEL-142).
    field_error_template_too_many = "Zu viele Kanäle, höchstens 500."
        | "Too many channels, 500 at most.";
    field_error_template_invalid = "Dieser Server lässt sich nicht als Vorlage speichern."
        | "This server can’t be saved as a template.";
    field_error_reaction_limit = "Eine Nachricht kann höchstens 20 verschiedene Reaktionen haben."
        | "A message can have at most 20 different reactions.";
    field_error_role_ids_invalid = "Eine Rolle wurde gelöscht. Prüfe die Auswahl."
        | "A role was deleted. Check the selection.";

    // Problems the sign-out strip shows (auth/session.ts).
    session_logout_unconfirmed = "Abmelden nicht bestätigt. Versuche es noch einmal."
        | "Sign-out not confirmed. Please try again.";

    // The auth frame.
    layout_invite_banner = "Melde dich an, um beizutreten." | "Sign in to join.";
    /// The placeholder while the session is checked.
    layout_connecting = "Verbinde…" | "Connecting…";

    // Shared by the auth pages.
    page_sending = "Wird gesendet…" | "Sending…";
    page_new_link_sent = "Neuer Link gesendet." | "New link sent.";
    page_check_inbox = "Postfach prüfen" | "Check your inbox";
    page_no_mail = "Keine E-Mail? Schau im Spam-Ordner nach." | "No email? Check your spam folder.";
    page_resend_link = "Link erneut senden" | "Send link again";
    page_other_address = "Andere Adresse verwenden" | "Use a different address";
    page_to_sign_in = "Zur Anmeldung" | "Go to sign-in";
    page_back_to_sign_in = "Zurück zur Anmeldung" | "Back to sign-in";
    page_forgot_password = "Passwort vergessen?" | "Forgot your password?";
    page_link_expired = "Link abgelaufen" | "Link expired";
    page_link_used = "Dieser Link ist abgelaufen oder wurde schon benutzt."
        | "This link has expired or has already been used.";

    // /login
    login_session_expired = "Sitzung abgelaufen. Melde dich erneut an."
        | "Session expired. Please sign in again.";
    login_signed_out = "Du wurdest abgemeldet. Melde dich neu an."
        | "You were signed out. Sign in again.";
    login_password_changed = "Passwort geändert. Melde dich neu an."
        | "Password changed. Sign in again.";
    login_account_disabled = "Dein Konto wurde vom Betreiber gesperrt."
        | "The operator has disabled your account.";
    login_account_deleted = "Dein Konto wurde gelöscht." | "Your account has been deleted.";
    login_account_deactivated = "Dein Konto ist deaktiviert. Anmelden stellt es wieder her."
        | "Your account is deactivated. Signing in restores it.";
    /// A sign-in of a deactivated account asks first (GEL-287).
    restore_title = "Dein Konto ist deaktiviert" | "Your account is deactivated";
    restore_lead = "Danach ist alles wie vorher." | "Everything will be as before.";
    restore_submit = "Konto wiederherstellen" | "Restore account";
    restore_cancel = "Abbrechen" | "Cancel";
    /// The same question for an account its owner deleted, while its
    /// grace period runs (GEL-291).
    restore_deletion_title = "Dein Konto wird gelöscht" | "Your account is scheduled for deletion";
    login_title = "Anmelden" | "Sign in";
    login_new_here = "Neu bei Gelabber?" | "New to Gelabber?";
    login_create_account = "Konto anlegen" | "Create account";
    login_no_account = "Noch kein Konto?" | "No account yet?";
    login_register = "Registrieren" | "Register";
    login_submit = "Anmelden" | "Sign in";
    login_submitting = "Anmelden…" | "Signing in…";
    // An address that was never confirmed (GEL-40), with account mail on.
    login_oidc_account_unverified = "Bestätige zuerst die E-Mail-Adresse deines Kontos."
        | "Confirm your account’s email address first.";
    confirm_help_provider_lead = "Wir schicken dir einen Bestätigungslink."
        | "We’ll send you a confirmation link.";
    confirm_help_send = "Bestätigungsmail senden" | "Send confirmation email";
    confirm_help_sent = "Falls es das Konto gibt, ist ein Link unterwegs."
        | "If the account exists, a link is on its way.";

    // /register and the mail it sends
    register_title = "Konto anlegen" | "Create account";
    register_have_account = "Schon registriert?" | "Already registered?";
    register_sign_in = "Anmelden" | "Sign in";
    register_username_hint = "Damit finden dich andere." | "Others find you with it.";
    /// The second step: the name others see, and the username.
    register_name_title = "Wie heißt du?" | "What’s your name?";
    register_submit = "Registrieren" | "Register";
    register_submitting = "Konto wird angelegt…" | "Creating account…";
    register_mail_sent = "Bestätigungslink an <b>{email}</b> gesendet. Er gilt 24 Stunden."
        | "Confirmation link sent to <b>{email}</b>. It is valid for 24 hours.";
    // The "Postfach prüfen" card asks again whether the address is confirmed.
    register_confirmed = "Ich habe bestätigt" | "I’ve confirmed it";
    register_not_confirmed = "Noch nicht bestätigt. Öffne den Link aus der Mail."
        | "Not confirmed yet. Open the link in the email.";

    // /forgot-password
    forgot_title = "Passwort vergessen" | "Forgot password";
    forgot_submit = "Link schicken" | "Send link";
    /// Opens the operator's imprint.
    forgot_contact = "Kontakt zum Betreiber" | "Contact the operator";
    forgot_no_mail = "Bitte deinen Betreiber, das Passwort zurückzusetzen."
        | "Ask your operator to reset the password.";
    forgot_mail_sent = "Falls es das Konto gibt, ist ein Link unterwegs. Er gilt eine Stunde."
        | "If the account exists, a link is on its way. It is valid for one hour.";

    // /reset-password
    reset_title = "Neues Passwort" | "New password";
    reset_lead = "Alle anderen Geräte werden abgemeldet." | "All other devices are signed out.";
    reset_password_label = "Neues Passwort" | "New password";
    reset_submit = "Passwort speichern" | "Save password";
    reset_submitting = "Wird gespeichert…" | "Saving…";
    reset_done = "Passwort geändert. Andere Geräte sind abgemeldet."
        | "Password changed. Other devices are signed out.";
    reset_providers_removed = "Verbinde deinen Anbieter unter Anmeldung & Sicherheit neu."
        | "Connect your provider again under Sign-in & security.";
    reset_request_new = "Neuen Link anfordern" | "Request a new link";

    // /verify-email
    verify_title = "E-Mail-Adresse bestätigen" | "Confirm email address";
    verify_lead = "Gib zur Bestätigung dein Passwort ein." | "Enter your password to confirm.";
    verify_submit = "Bestätigen" | "Confirm";
    verify_submitting = "Wird bestätigt…" | "Confirming…";
    verify_done = "E-Mail-Adresse bestätigt." | "Email address confirmed.";
    verify_sign_in_for_new = "Melde dich an, um einen neuen zu erhalten."
        | "Sign in to get a new one.";

    // /invite/{code}
    invite_load_failed = "Einladung konnte nicht geladen werden" | "The invite couldn’t be loaded";
    /// Without a session (GEL-123).
    invite_create_account = "Konto anlegen und beitreten" | "Create account to join";
    invite_create_account_to_request = "Konto anlegen und Beitritt anfragen"
        | "Create account to request to join";
    /// Where a link leads to a request to join (GEL-153).
    invite_needs_approval = "Der Beitritt braucht eine Freigabe." | "Joining needs approval.";
    invite_requested = "Deine Anfrage wartet auf eine Antwort."
        | "Your request is waiting for an answer.";
    invite_sign_in = "Anmelden" | "Sign in";
    invite_dead_signed_out = "Dieser Link gilt nicht mehr." | "This link is no longer valid.";
    invite_to_servers = "Zu deinen Servern" | "Go to your servers";
    invite_to_server = "Zum Server" | "Go to server";
    invite_join = "Beitreten" | "Join";
    invite_joining = "Beitreten…" | "Joining…";
    invite_invited_to = "Einladung zu" | "Invitation to";
    invite_banned_title = "Kein Zutritt" | "No entry";
    /// Under a ban's reason, if it has one (GEL-118).
    invite_banned_lift = "Nur Moderatoren können dich entsperren."
        | "Only moderators can lift the ban.";
    invite_dead_title = "Einladung nicht nutzbar" | "Invite can’t be used";
    invite_not_found = "Dieser Link gilt nicht mehr." | "This link is no longer valid.";
    invite_ask_for_new = "Frag nach einem neuen Link." | "Ask for a new link.";
    invite_expiry_expired = "abgelaufen" | "expired";

    // Unknown paths
    not_found_title = "Seite nicht gefunden" | "Page not found";
    not_found_home = "Zur Startseite" | "Go to the start page";

    // The legal pages' links under the card (public-pages.json).
    legal_label = "Rechtliches" | "Legal";
    legal_imprint = "Impressum" | "Imprint";
    legal_privacy = "Datenschutz" | "Privacy";
    legal_terms = "Nutzungsbedingungen" | "Terms";
    // Under an operator's measure (GEL-176): whom to object to, followed
    // by the contact's address or URL, else "Impressum" as a link.
    measure_contact = "Wende dich an den Betreiber:" | "Contact the operator:";
    measure_review = "Einspruch: Antworte auf die E-Mail dazu."
        | "To appeal, reply to the email about it.";
    // Sign-in through a provider (#518): its API error codes, the
    // `oidc_error` a flow can end with, and the page the system browser
    // shows when it hands the result back to the app.
    error_oidc_unavailable = "Der Anbieter antwortet nicht. Versuche es später."
        | "The provider isn’t responding. Try again later.";
    error_oidc_email_unverified = "Dein Anbieter hat deine E-Mail-Adresse nicht bestätigt."
        | "Your provider has not confirmed your email address.";
    error_oidc_account_unverified = "Melde dich mit Passwort an und verbinde den Anbieter unter Sicherheit."
        | "Sign in with your password and connect the provider under Security.";
    error_identity_taken = "Gehört schon zu einem anderen Gelabber-Konto."
        | "Already belongs to another Gelabber account.";
    error_password_required = "Lege zuerst ein Passwort fest." | "Set a password first.";
    error_reauth_required = "Melde dich zur Bestätigung noch einmal an."
        | "Sign in again to confirm.";
    error_two_factor_on = "Die Authenticator-App ist schon eingerichtet."
        | "The authenticator app is already set up.";
    error_oidc_wrong_origin = "Öffne Gelabber unter seiner richtigen Adresse."
        | "Open Gelabber at its proper address.";
    error_session_changed = "Hier ist jetzt ein anderes Konto angemeldet."
        | "Another account is signed in here now.";
    error_passkey_rejected = "Dieser Passkey gehört zu keinem Konto."
        | "This passkey belongs to no account.";
    error_last_sign_in_method = "Lege zuerst ein Passwort fest." | "Set a password first.";
    error_passkey_limit = "Du hast schon 20 Passkeys. Entferne zuerst einen."
        | "You already have 20 passkeys. Remove one first.";
    oidc_error_cancelled = "Anmeldung abgebrochen." | "Sign-in cancelled.";
    oidc_error_expired = "Anmeldung abgelaufen. Versuche es noch einmal."
        | "Sign-in expired. Please try again.";
    oidc_error_failed = "Anmeldung fehlgeschlagen. Versuche es noch einmal."
        | "Sign-in failed. Please try again.";
    // Native only: the system browser's page after the loopback callback.
    oidc_loopback_done = "Du kannst dieses Fenster schließen und zu Gelabber zurückkehren."
        | "You can close this window and return to Gelabber.";
    error_invitation_required = "Zum Registrieren brauchst du eine Einladung."
        | "You need an invitation to register.";
    error_invitation_invalid = "Diese Einladung ist unbekannt, abgelaufen oder schon benutzt."
        | "This invitation is unknown, expired or already used.";
    error_account_disabled = "Dieses Konto ist gesperrt." | "This account has been disabled.";
    error_account_deactivated = "Dieses Konto ist deaktiviert." | "This account is deactivated.";
    error_user_deactivated = "Dieses Konto ist deaktiviert." | "This account is deactivated.";
    /// Writing into the DM of a deleted account (GEL-291).
    error_peer_deleted = "Dieses Konto wurde gelöscht." | "This account was deleted.";
    /// The server names whom in its own message (GEL-311); this is for
    /// an answer without one.
    error_group_member_refused = "Jemand kann nicht hinzugefügt werden." | "Someone can't be added.";
    error_group_full = "Eine Gruppe hat höchstens zehn Mitglieder." | "A group has ten members at most.";
    error_server_blocked = "Dieser Server wurde vom Betreiber gesperrt."
        | "This server has been blocked by the operator.";
    /// A write, reaction or voice join during one's own timeout (GEL-113)
    /// that this client did not know of yet; once it does, the sentence
    /// names the end (`servers::timed_out_until`).
    error_timed_out = "Du hast in diesem Server eine Auszeit." | "You have a timeout in this server.";
    /// A write, reaction or voice join during one's own waiting period as a
    /// new member (GEL-157) that this client did not know of yet; once it
    /// does, the sentence says when (`servers::waiting_until`).
    error_waiting_period = "Du kannst auf diesem Server bald schreiben." | "You can write in this server soon.";
    /// A voice channel at its user limit (GEL-158).
    error_channel_full = "Dieser Kanal ist voll." | "This channel is full.";
    /// A conversation's call (GEL-322) that ended before the join.
    error_call_over = "Der Anruf ist schon vorbei." | "The call is already over.";
    /// A conversation nobody can call right now; it does not say why.
    error_call_unavailable = "Der Anruf ist gerade nicht möglich." | "The call isn’t possible right now.";
    /// A join while the server pauses every way in (GEL-157).
    error_joins_paused = "Dieser Server nimmt gerade keine neuen Mitglieder auf."
        | "This server is not accepting new members right now.";
    /// A new direct message, or one into one's own open request, while a
    /// server both share pauses new direct messages (GEL-157).
    error_dms_paused = "Neue Direktnachrichten sind gerade pausiert."
        | "New direct messages are paused right now.";
    /// The invite page's heading when the server pauses joins (GEL-157);
    /// "Erneut versuchen" stays.
    invite_joins_paused_title = "Beitritt gerade pausiert" | "Joining is paused";
    error_join_request_required = "Diesem Server trittst du nur auf Anfrage bei."
        | "This server can only be joined by request.";
    error_join_request_declined = "Nicht angenommen. Frag in ein paar Tagen wieder."
        | "Not accepted. Ask again in a few days.";
    error_join_requests_full = "Zu viele offene Anfragen. Versuche es später."
        | "Too many open requests. Try again later.";
    error_already_member = "Du bist schon Mitglied dieses Servers."
        | "You are already a member of this server.";
    // A server's blocked words in names (GEL-154).
    error_name_blocked = "Dein Name ist auf diesem Server nicht erlaubt."
        | "Your name is not allowed on this server.";
    /// `too_many_mentions` without the answer's `limit`.
    error_too_many_mentions_plain = "Zu viele Erwähnungen." | "Too many mentions.";
    error_owns_servers = "Übergib oder lösche zuerst deine Server."
        | "Hand over or delete your servers first.";
    error_export_pending = "Dein Export wird schon erstellt." | "Your export is already being prepared.";
    error_dm_not_allowed = "Schick zuerst eine Freundschaftsanfrage."
        | "Send a friend request first.";
    error_message_request_pending = "Nimm die Nachrichtenanfrage an, um zu antworten."
        | "Accept the message request to reply.";
    error_message_request_limit = "Warte, bis die Anfrage angenommen ist."
        | "Wait until the request is accepted.";
    error_already_friends = "Ihr seid schon befreundet." | "You are already friends.";
    error_friend_request_declined = "Eine neue Freundschaftsanfrage geht erst später wieder."
        | "You can send a new friend request later.";
    error_friend_requests_full = "Zu viele offene Freundschaftsanfragen."
        | "Too many open friend requests.";
    error_blocked = "Du hast diese Person blockiert." | "You have blocked this person.";
    error_dm_closed = "Du kannst in dieser Unterhaltung keine Nachrichten senden."
        | "You can’t send messages in this conversation.";
    error_blocks_full = "Du blockierst schon so viele Leute wie möglich."
        | "You already block as many people as you can.";
    error_gif_favourites_full = "Du hast schon 100 GIF-Favoriten. Entferne zuerst einen."
        | "You already have 100 favourite GIFs. Remove one first.";
    error_role_hierarchy = "Geht nur unter deiner höchsten Rolle."
        | "Only works below your highest role.";
    error_permission_not_held = "Du kannst nur Rechte vergeben, die du selbst hast."
        | "You can only grant permissions you hold yourself.";
    error_own_manage_server = "Du kannst dir „Server verwalten“ nicht selbst wegnehmen."
        | "You cannot take “Manage server” away from yourself.";
    error_administrator_owner_only = "Nur der Inhaber kann „Administrator“ vergeben oder wegnehmen."
        | "Only the owner can grant or take away “Administrator”.";
    error_update_required = "Diese Version ist zu alt. Lade die neue herunter."
        | "This version is too old. Download the new one.";
    field_error_self = "Das bist du selbst." | "That is you.";
    field_error_request_link = "Noch keine Links, bis die Anfrage angenommen ist."
        | "No links until the request is accepted.";
    field_error_request_mention = "In einer Nachrichtenanfrage gehen keine Erwähnungen."
        | "Mentions can’t go in a message request.";
    field_error_request_text_only = "In einer Nachrichtenanfrage geht nur Text."
        | "A message request takes text only.";
    field_error_friend_code_invalid = "Ein Freundescode hat acht Zeichen, etwa K7QX-M2PD."
        | "A friend code has eight characters, like K7QX-M2PD.";
    field_error_friend_code_unknown = "Zu diesem Code gibt es kein Konto. Prüf, ob er stimmt."
        | "No account has this code. Check that it is right.";

    // Usernames (GEL-269), wherever one is typed: registration, the profile
    // form, the one-time dialog and "Freund hinzufügen".
    field_error_name_required = "Gib deinen Namen ein." | "Enter your name.";
    field_error_email_required = "Gib deine E-Mail-Adresse ein." | "Enter your email address.";
    field_error_password_required = "Gib dein Passwort ein." | "Enter your password.";
    field_error_username_required = "Gib einen Benutzernamen ein." | "Enter a username.";
    field_error_username_too_short = "Mindestens 2 Zeichen." | "At least 2 characters.";
    field_error_username_too_long = "Höchstens 32 Zeichen." | "At most 32 characters.";
    field_error_username_invalid = "Erlaubt sind a–z, 0–9, _ und . (keine zwei Punkte hintereinander)."
        | "Use a–z, 0–9, _ and . (no two dots in a row).";
    field_error_username_taken = "Dieser Benutzername ist vergeben." | "This username is taken.";
    field_error_username_unknown = "Niemand hat diesen Benutzernamen oder Freundescode."
        | "Nobody has this username or friend code.";
    /// `username_change_limit` without the answer's `retry_after`.
    error_username_change_limit = "Du hast deinen Benutzernamen schon zweimal in 7 Tagen geändert."
        | "You changed your username twice in 7 days.";
    // The one-time dialog for an account whose username the server made up.
    username_prompt_title = "Wähle deinen Benutzernamen" | "Pick your username";
    username_prompt_text = "So finden dich andere." | "This is how others find you.";

    // Sign-in through a provider on /login and /register (#518): Google's
    // own wording for its button, the divider above the form, and, native
    // only, the card while the system browser has the sign-in.
    oidc_sign_in_with_google = "Über Google anmelden" | "Sign in with Google";
    oidc_sign_up_with_google = "Über Google registrieren" | "Sign up with Google";
    oidc_or = "oder" | "or";
    oidc_waiting = "Weiter im Browser …" | "Continue in your browser …";
    // Sign-in with a passkey on /login (GEL-262): the app cannot ask for
    // one itself, the system browser does.
    passkey_sign_in = "Mit Passkey anmelden" | "Sign in with a passkey";
    passkey_waiting = "Melde dich im Browser mit deinem Passkey an."
        | "Sign in with your passkey in the browser.";
    // Sign-in by approval from a signed-in device (GEL-266): /login shows a
    // code and its QR code until another device approves it.
    device_sign_in = "Mit anderem Gerät anmelden" | "Sign in with another device";
    device_sign_in_lead = "Auf einem angemeldeten Gerät: Einstellungen › Anmeldung & Sicherheit › Geräte"
        | "On a signed-in device: Settings › Sign-in & security › Devices";
    device_sign_in_qr = "QR-Code zum Anmelden dieses Geräts" | "QR code to sign in this device";
    device_sign_in_creating = "Code wird erstellt …" | "Creating a code …";
    // /sign-in/code: the second step for an account with two-factor sign-in.
    sign_in_code_title = "Code eingeben" | "Enter code";
    sign_in_code_lead = "Code aus deiner Authenticator-App" | "Code from your authenticator app";
    sign_in_code_hint = "Ohne die App geht auch ein Wiederherstellungscode."
        | "Without the app, a recovery code works too.";
    sign_in_code_expired = "Zu viel Zeit vergangen. Melde dich noch einmal an."
        | "Too much time has passed. Sign in again.";
    // /sign-in/name: a first sign-in through a provider picks its name.
    sign_in_name_title = "Name wählen" | "Choose your name";
    sign_in_name_lead = "So sehen dich andere." | "This is how others see you.";
    /// Split with [`crate::pieces`]; `{provider}` and `{email}` are filled
    /// in afterwards.
    sign_in_name_signed_in_as = "Angemeldet mit {provider} als <b>{email}</b>"
        | "Signed in with {provider} as <b>{email}</b>";
    sign_in_name_submit = "Konto anlegen" | "Create account";
    sign_in_name_submitting = "Konto wird angelegt…" | "Creating account…";
    sign_in_name_expired_title = "Anmeldung abgelaufen" | "Sign-in expired";
    sign_in_name_expired = "Melde dich noch einmal an, um dein Konto anzulegen."
        | "Sign in again to create your account.";
    // /register on an invitation-only instance (#517).
    field_label_invitation = "Einladungscode" | "Invitation code";
    register_invitation_only = "Gelabber ist gerade nur mit Einladung offen."
        | "Gelabber is open by invitation only for now.";
    // /register and /sign-in/name (GEL-251): the published pages a new
    // account accepts, split with [`crate::pieces`]; one variant per pair.
    consent_terms_and_privacy = "Wenn du ein Konto anlegst, akzeptierst du die <terms>Nutzungsbedingungen</terms> und die <privacy>Datenschutzerklärung</privacy>"
        | "By creating an account you accept the <terms>Terms</terms> and the <privacy>Privacy policy</privacy>";
    consent_terms = "Wenn du ein Konto anlegst, akzeptierst du die <terms>Nutzungsbedingungen</terms>"
        | "By creating an account you accept the <terms>Terms</terms>";
    consent_privacy = "Wenn du ein Konto anlegst, akzeptierst du die <privacy>Datenschutzerklärung</privacy>"
        | "By creating an account you accept the <privacy>Privacy policy</privacy>";
    field_error_password_too_common = "Dieses Passwort ist zu verbreitet. Wähle ein anderes."
        | "This password is too common. Choose another one.";
    field_error_age_unconfirmed = "Bestätige dein Alter, um ein Konto anzulegen."
        | "Confirm your age to create an account.";
}

/// `consent.age`: the box a new account ticks when the instance has a
/// minimum age (GEL-251).
pub fn consent_age(age: u8) -> String {
    match get() {
        Locale::De => format!("Ich bin mindestens {age} Jahre alt"),
        Locale::En => format!("I am at least {age} years old"),
    }
}

/// `oidc.signInWith`: the button of a provider other than Google.
pub fn oidc_sign_in_with(provider: &str) -> String {
    match get() {
        Locale::De => format!("Mit {provider} anmelden"),
        Locale::En => format!("Sign in with {provider}"),
    }
}

/// `oidc.signUpWith`: the button of a provider other than Google on
/// /register.
pub fn oidc_sign_up_with(provider: &str) -> String {
    match get() {
        Locale::De => format!("Mit {provider} registrieren"),
        Locale::En => format!("Sign up with {provider}"),
    }
}

/// `oidc.redirecting`: a provider button while the flow starts.
pub fn oidc_redirecting(provider: &str) -> String {
    match get() {
        Locale::De => format!("Weiter zu {provider}…"),
        Locale::En => format!("Continuing to {provider}…"),
    }
}

/// `error.server`: a server fault with its reference (GEL-216).
pub fn error_server(reference: &str) -> String {
    match get() {
        Locale::De => format!("Da ist etwas schiefgelaufen. Referenz: {reference}"),
        Locale::En => format!("Something went wrong on the server. Reference: {reference}"),
    }
}

/// `fieldError.required`: "{label}: Angabe fehlt.".
pub fn field_error_required(label: &str) -> String {
    match get() {
        Locale::De => format!("{label}: Angabe fehlt."),
        Locale::En => format!("{label}: required."),
    }
}

/// `fieldError.fileTooLarge`: a file over the server's limit, `max` as
/// "100 MB" (GEL-614).
pub fn field_error_file_too_large(max: &str) -> String {
    match get() {
        Locale::De => format!("Die Datei ist zu groß (max. {max})."),
        Locale::En => format!("The file is too large (max. {max})."),
    }
}

/// `fieldError.tooLarge`: a message's files over the server's limit.
pub fn field_error_too_large(max: &str) -> String {
    match get() {
        Locale::De => format!("Alle Dateien zusammen sind zu groß (max. {max})."),
        Locale::En => format!("All files together are too large (max. {max})."),
    }
}

/// `fieldError.passwordTooShort`, also the password fields' hint
/// (`page.passwordHint`).
pub fn field_error_password_too_short(min: usize) -> String {
    match get() {
        Locale::De => format!("Mindestens {min} Zeichen."),
        Locale::En => format!("At least {min} characters."),
    }
}

/// `fieldError.tooShort`.
pub fn field_error_too_short(label: &str) -> String {
    match get() {
        Locale::De => format!("{label}: zu kurz."),
        Locale::En => format!("{label}: too short."),
    }
}

/// `fieldError.tooLong`.
pub fn field_error_too_long(label: &str) -> String {
    match get() {
        Locale::De => format!("{label}: zu lang."),
        Locale::En => format!("{label}: too long."),
    }
}

/// `fieldError.invalid`.
pub fn field_error_invalid(label: &str) -> String {
    match get() {
        Locale::De => format!("{label}: ungültige Angabe."),
        Locale::En => format!("{label}: not valid."),
    }
}

/// `form.rateLimited`: a rate limit with a known wait.
pub fn form_rate_limited(count: u64) -> String {
    match get() {
        Locale::De => format!(
            "Zu viele Versuche. Bitte {count} {} warten.",
            plural(count, "Sekunde", "Sekunden")
        ),
        Locale::En => format!(
            "Too many attempts. Please wait {count} {}.",
            plural(count, "second", "seconds")
        ),
    }
}

/// `form.rateLimitedMinutes`: [`form_rate_limited`] for a longer wait.
pub fn form_rate_limited_minutes(count: u64) -> String {
    match get() {
        Locale::De => format!(
            "Zu viele Versuche. Bitte {count} {} warten.",
            plural(count, "Minute", "Minuten")
        ),
        Locale::En => format!(
            "Too many attempts. Please wait {count} {}.",
            plural(count, "minute", "minutes")
        ),
    }
}

/// `page.resendIn`: the resend button while it waits.
pub fn page_resend_in(seconds: u64) -> String {
    match get() {
        Locale::De => format!("Erneut senden ({seconds} s)"),
        Locale::En => format!("Send again ({seconds} s)"),
    }
}

/// "Grund: {reason}": why a measure was taken against the account or
/// server, as its moderators (a ban, GEL-118) or the operator (GEL-176)
/// gave it.
pub fn measure_reason(reason: &str) -> String {
    match get() {
        Locale::De => format!("Grund: {reason}"),
        Locale::En => format!("Reason: {reason}"),
    }
}

/// "Bis {date}": when the operator's measure ends; `date` is the local
/// date and time (GEL-176).
pub fn measure_until(date: &str) -> String {
    match get() {
        Locale::De => format!("Bis {date}"),
        Locale::En => format!("Until {date}"),
    }
}

/// `invite.members`.
pub fn invite_members(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} {}", plural(count, "Mitglied", "Mitglieder")),
        Locale::En => format!("{n} {}", plural(count, "member", "members")),
    }
}

/// The invite's expiry (servers `expiry.in`): `when` is relative, "morgen"
/// / "tomorrow".
pub fn invite_expiry_in(when: &str) -> String {
    match get() {
        Locale::De => format!("läuft {when} ab"),
        Locale::En => format!("expires {when}"),
    }
}

/// Days ahead as `Intl.RelativeTimeFormat` with `numeric: "auto"` says
/// them: "morgen", "übermorgen", "in 3 Tagen" / "tomorrow", "in 2 days".
pub fn invite_expiry_days(days: i64) -> String {
    match (get(), days) {
        (Locale::De, 1) => "morgen".to_owned(),
        (Locale::De, 2) => "übermorgen".to_owned(),
        (Locale::En, 1) => "tomorrow".to_owned(),
        _ => format_relative(days, Unit::Day),
    }
}

/// `error.friendRequestDeclinedIn`: when a declined friend request may be
/// sent again, within the hour; `minutes` from now.
pub fn error_friend_request_declined_in(minutes: i64) -> String {
    let when = format_relative(minutes, Unit::Minute);
    match get() {
        Locale::De => format!("Eine neue Freundschaftsanfrage geht {when} wieder."),
        Locale::En => format!("You can send a new friend request {when}."),
    }
}

/// `error.friendRequestDeclinedFrom`: the same from an hour on, with the
/// time of day; `time` is formatted already.
pub fn error_friend_request_declined_from(time: &str) -> String {
    match get() {
        Locale::De => format!("Eine neue Freundschaftsanfrage geht ab {time} wieder."),
        Locale::En => format!("You can send a new friend request from {time}."),
    }
}

/// `error.usernameChangeLimit`: `when` the username may change again, "in
/// 3 Tagen" / "in 3 days" (GEL-269).
pub fn error_username_change_limit_in(when: &str) -> String {
    let limit = error_username_change_limit();
    match get() {
        Locale::De => format!("{limit} Wieder möglich {when}."),
        Locale::En => format!("{limit} Possible again {when}."),
    }
}

/// The one-time dialog's way out: "@lena.4821 behalten".
pub fn username_prompt_keep(username: &str) -> String {
    match get() {
        Locale::De => format!("@{username} behalten"),
        Locale::En => format!("Keep @{username}"),
    }
}

/// `error.tooManyMentions`: a send or edit over the server's mention
/// limit (GEL-154); `limit` is the answer's.
pub fn error_too_many_mentions(limit: u16) -> String {
    match get() {
        Locale::De => format!("Höchstens {limit} Erwähnungen pro Nachricht."),
        Locale::En => format!("At most {limit} mentions per message."),
    }
}

/// `error.joinRequestDeclinedUntil`: a declined request to join names the
/// day from which the person may ask again; `date` is formatted already.
pub fn error_join_request_declined_until(date: &str) -> String {
    match get() {
        Locale::De => format!("Nicht angenommen. Wieder möglich ab {date}."),
        Locale::En => format!("Not accepted. Possible again from {date}."),
    }
}

/// The restore question of an account whose deletion is due on `date`
/// (GEL-291).
pub fn restore_deletion_lead(date: &str) -> String {
    match get() {
        Locale::De => format!("Am {date} wird es endgültig gelöscht."),
        Locale::En => format!("It will be deleted for good on {date}."),
    }
}

/// The login page after deleting the account here, while its grace
/// period runs until `date` (GEL-291).
pub fn login_account_deletion_due(date: &str) -> String {
    match get() {
        Locale::De => {
            format!("Dein Konto wird am {date} gelöscht. Melde dich an, um es zu behalten.")
        }
        Locale::En => format!("Your account will be deleted on {date}. Sign in to keep it."),
    }
}
