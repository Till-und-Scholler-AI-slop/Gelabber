import {
  createRootRoute,
  createRoute,
  createRouter,
  notFound,
  redirect,
} from "@tanstack/react-router";

import { validateDesktopSearch } from "./auth/desktopHandoff.ts";
import {
  APPROVE_DEVICE_PATH,
  approvalTarget,
  parseDeviceCode,
} from "./auth/deviceSignIn.ts";
import { safeRedirect } from "./auth/redirect.ts";
import { deletionDate } from "./auth/restore.ts";
import { isOidcError, type OidcError } from "./auth/rules.ts";
import { currentUserId, takeStamp } from "./auth/scope.ts";
import { DEVICES_PATH, SECURITY_PATH } from "./auth/signInMethods.ts";
import {
  ensureSession,
  isSessionEndReason,
  type SessionEndReason,
  useSession,
  useSessionProblems,
} from "./auth/session.ts";
import { AppShell } from "./components/AppShell.tsx";
import { lazyPart } from "./components/lazyPart.tsx";
import { MainSkeleton } from "./components/ui/Skeleton.tsx";
import { ChannelPage } from "./pages/ChannelPage.tsx";
import { DmChannelPage } from "./pages/DmChannelPage.tsx";
import { DmIndexPage } from "./pages/DmIndexPage.tsx";
import { FriendsPage } from "./friends/FriendsPage.tsx";
import { OperatorConversationPage } from "./operatorMessages/OperatorConversation.tsx";
import { parseFriendCode } from "./friends/code.ts";
import { validateFriendsSearch } from "./friends/search.ts";
import { AppPlaceholder, AuthLayout } from "./pages/AuthLayout.tsx";
import { ForgotPasswordPage } from "./pages/ForgotPasswordPage.tsx";
import { InvitePage } from "./pages/InvitePage.tsx";
import { TemplatePage } from "./pages/TemplatePage.tsx";
import { LoginPage } from "./pages/LoginPage.tsx";
import { NotFound, NotFoundCard } from "./pages/NotFound.tsx";
import { NotFoundPage } from "./pages/NotFoundPage.tsx";
import { PasskeySignInPage } from "./pages/PasskeySignInPage.tsx";
import { RegisterPage } from "./pages/RegisterPage.tsx";
import { ResetPasswordPage } from "./pages/ResetPasswordPage.tsx";
import { RouteErrorPage } from "./pages/RouteErrorPage.tsx";
import { ServerPage } from "./pages/ServerPage.tsx";
import { SignInCodePage } from "./pages/SignInCodePage.tsx";
import { SignInNamePage } from "./pages/SignInNamePage.tsx";
import {
  DEFAULT_SETTINGS_AREA,
  settingsListFirst,
  settingsPlace,
} from "./pages/settingsAreas.ts";
import { recordSettingsOrigin } from "./pages/settingsClose.ts";
import {
  SettingsListPage,
  UserSettingsPage,
} from "./pages/UserSettingsPage.tsx";
import { VerifyEmailPage } from "./pages/VerifyEmailPage.tsx";
import { WhiteboardPage } from "./whiteboard/WhiteboardPage.tsx";
import { ConfirmEmailPage } from "./pages/ConfirmEmailPage.tsx";
import { WorkspaceIndexPage } from "./pages/WorkspaceIndexPage.tsx";
import { WorkspaceLayout } from "./pages/WorkspaceLayout.tsx";
import { DiscoverPage } from "./pages/DiscoverPage.tsx";
import { OwnRequestsPage } from "./pages/OwnRequestsPage.tsx";
import { ensureDirectoryStatus } from "./discover/queries.ts";
import { ensureFeedbackStatus } from "./feedback/queries.ts";
import { validateDiscoverSearch } from "./discover/search.ts";
import { validateConversationSearch } from "./messages/appLinks.ts";
import { requestMessageJump } from "./messages/messageJump.ts";
import { queryClient } from "./queryClient.ts";
import { openJoinDialog } from "./servers/joinDialog.ts";
import { placeFromPath, useLastPlace } from "./servers/lastPlace.ts";
import { SharePage } from "./share/SharePage.tsx";
import {
  conversationFromPath,
  useRecentPlaces,
} from "./servers/recentPlaces.ts";
import { translate } from "./i18n/catalog.ts";
import { shell } from "./i18n/catalogs/shell.ts";
import { operator } from "./i18n/catalogs/operator.ts";
import {
  DEFAULT_OPERATOR_PAGE,
  isOperatorPage,
  oldOperatorPage,
  validateOperatorSearch,
} from "./operator/areas.ts";

// Server settings are a chunk of their own. Not `lazyRouteComponent`: it
// reloads the page when a deploy removed the chunk, which ends a call.
const ServerSettings = lazyPart(
  () =>
    import("./pages/ServerSettingsPage.tsx").then(
      (module) => module.ServerSettingsPage,
    ),
  () => translate(shell, "lazyPart.serverSettingsFailed"),
);

// The operator area "Betrieb" is one chunk too, like the server settings.
const OperatorArea = lazyPart(
  () =>
    import("./operator/OperatorArea.tsx").then((module) => module.OperatorArea),
  () => translate(operator, "lazyPartFailed"),
);

const rootRoute = createRootRoute({
  component: AppShell,
});

export type AuthSearch = {
  redirect?: string;
  /** Why the session ended while the app was open (GEL-83), as the
   * gateway's close frame said; "expired" when nothing said why.
   * "deleted": the account was deleted (#519). */
  reason?: SessionEndReason;
  /** Carried from sign-in to "Passwort vergessen", so it is not retyped. */
  email?: string;
  /** A beta invitation's code (`/register?invitation=…`), which pre-fills
   * the register page's invitation field. */
  invitation?: string;
  /** Why a Google sign-in sent the visitor here instead of signing in. */
  oidc_error?: OidcError;
  /** Which provider's sign-in found a deactivated account, so it can start
   * again with `restore` (GEL-287). */
  provider?: string;
  /** When the account's scheduled deletion is carried out (RFC 3339): after
   * deleting it here, or from a provider sign-in that found it waiting
   * (GEL-291). */
  until?: string;
};

/** A provider's id as the API names it (`oidc_providers.id`). */
const PROVIDER_ID = /^[a-z0-9_-]{1,32}$/;

export const validateAuthSearch = (
  search: Record<string, unknown>,
): AuthSearch => {
  const out: AuthSearch = {};
  const target = safeRedirect(search.redirect);
  if (target) out.redirect = target;
  if (isSessionEndReason(search.reason)) out.reason = search.reason;
  if (
    typeof search.email === "string" &&
    search.email.length > 0 &&
    search.email.length <= 254
  )
    out.email = search.email;
  // The router reads an all-digit code as a number.
  const invitation =
    typeof search.invitation === "number" &&
    Number.isSafeInteger(search.invitation)
      ? String(search.invitation)
      : search.invitation;
  if (typeof invitation === "string" && /^[A-Za-z0-9]{1,64}$/.test(invitation))
    out.invitation = invitation;
  if (isOidcError(search.oidc_error)) out.oidc_error = search.oidc_error;
  if (typeof search.provider === "string" && PROVIDER_ID.test(search.provider))
    out.provider = search.provider;
  const until = deletionDate(search.until);
  if (until && until.length <= 40) out.until = until;
  return out;
};

/**
 * Guard for signed-in pages: waits for the (single) session bootstrap.
 * Anonymous visitors go to the login and come back here afterwards.
 */
async function requireUser({ location }: { location: { href: string } }) {
  await ensureSession();
  if (useSession.getState().status === "unknown") return;
  if (useSession.getState().status !== "authenticated") {
    throw redirect({
      to: "/login",
      search: location.href === "/" ? {} : { redirect: location.href },
      replace: true,
    });
  }
}

/** Guard for login/register: a signed-in user goes straight in. */
async function requireAnonymous({ search }: { search: AuthSearch }) {
  await ensureSession();
  if (useSession.getState().status === "authenticated") {
    throw redirect({ href: signedInTarget(search), replace: true });
  }
}

/**
 * Where a signed-in visitor of login or register goes. A failed provider
 * sign-in started from Sicherheit ("Mit Google bestätigen") comes back to
 * `/login` while the tab is still signed in; its error goes on to Sicherheit,
 * which shows it.
 */
export function signedInTarget(search: AuthSearch): string {
  const target = search.redirect ?? "/";
  if (!search.oidc_error) return target;
  // Also from the Konto löschen dialog, which comes back with `?delete=1`.
  const [path, query] = target.split("?", 2);
  if (path !== SECURITY_PATH && path !== DEVICES_PATH) return target;
  const params = new URLSearchParams(query);
  params.set("oidc_error", search.oidc_error);
  return `${path}?${params}`;
}

// The profile became the first settings area; old links and bookmarks land
// there (the workspace guard sends signed-out visitors to the login first).
const profileRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/profile",
  beforeLoad: () => {
    throw redirect({
      to: "/settings/$area",
      params: { area: "profile" },
      replace: true,
    });
  },
});

// The QR code of "Mit anderem Gerät anmelden" (GEL-266) leads here with the
// code in the fragment. It goes on to Sicherheit, whose dialog asks to
// approve it; the workspace guard sends a signed-out visitor through the
// sign-in first, and back.
const approveDeviceRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: APPROVE_DEVICE_PATH,
  beforeLoad: ({ location }) => {
    const code = parseDeviceCode(location.hash.replace(/^#/, ""));
    throw redirect({ href: approvalTarget(code), replace: true });
  },
});

// A friend link (GEL-285) opens "Freund hinzufügen" with its code in the field;
// the workspace guard sends a signed-out visitor through the sign-in first,
// and back. A code that cannot be one is left out.
const friendLinkRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/friend/$code",
  beforeLoad: ({ params }) => {
    const code = parseFriendCode(params.code);
    throw redirect({
      to: "/d/friends",
      search: code ? { tab: "add", code } : { tab: "add" },
      replace: true,
    });
  },
});

// ---------------------------------------------------------------------------
// The front door: sign-in, mail links and the invite landing, without the
// app header (`bare`).

const authLayout = createRoute({
  getParentRoute: () => rootRoute,
  id: "auth",
  staticData: { bare: true },
  component: AuthLayout,
  notFoundComponent: NotFoundCard,
});

const loginRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/login",
  validateSearch: validateAuthSearch,
  beforeLoad: requireAnonymous,
  component: LoginPage,
});

const registerRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/register",
  validateSearch: validateAuthSearch,
  beforeLoad: requireAnonymous,
  component: RegisterPage,
});

const forgotPasswordRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/forgot-password",
  validateSearch: validateAuthSearch,
  // Open signed in too: expired reset links and the verify page link here,
  // and "Sicherheit" needs the current password.
  beforeLoad: () => ensureSession(),
  component: ForgotPasswordPage,
});

// Mailed links work signed in or not: either ends with this tab signed in
// to the account the link belongs to.
const resetPasswordRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/reset-password",
  beforeLoad: () => ensureSession(),
  component: ResetPasswordPage,
});

const verifyEmailRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/verify-email",
  beforeLoad: () => ensureSession(),
  component: VerifyEmailPage,
});

// The link that moves an account to a new address (GEL-273).
const confirmEmailRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/confirm-email",
  beforeLoad: () => ensureSession(),
  component: ConfirmEmailPage,
});

/** The address of the workspace page on screen, or the start page. */
function openWorkspacePage(): string {
  const { matches, resolvedLocation } = router.state;
  return resolvedLocation &&
    matches.some((match) => match.routeId === "/workspace")
    ? resolvedLocation.href
    : "/";
}

const inviteRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/invite/$code",
  // Most people opening an invite have no account yet: the page shows them
  // the server first (GEL-123). Signed in, it opens as a dialog over the
  // page that is open.
  beforeLoad: async ({ params, preload }) => {
    await ensureSession();
    if (preload || useSession.getState().status !== "authenticated") return;
    openJoinDialog(params.code);
    throw redirect({ href: openWorkspacePage(), replace: true });
  },
  component: InvitePage,
});

// Unlike an invite, a template is for people with an account (GEL-142).
const templateRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/template/$code",
  beforeLoad: requireUser,
  component: TemplatePage,
});

// A first sign-in through a provider names its new account here; the
// token in the fragment works signed in or not, like a mailed link.
const signInNameRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/sign-in/name",
  beforeLoad: () => ensureSession(),
  component: SignInNamePage,
});

// An account with two-factor sign-in (GEL-258) enters its code here, after a
// password or a provider. Like the name step it works signed in or not.
const signInCodeRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/sign-in/code",
  validateSearch: validateAuthSearch,
  beforeLoad: () => ensureSession(),
  component: SignInCodePage,
});

// The desktop app's passkey sign-in (GEL-262), in the system browser. It
// signs in for the app, so it works whoever this browser is signed in as.
const passkeySignInRoute = createRoute({
  getParentRoute: () => authLayout,
  path: "/passkey-sign-in",
  validateSearch: validateDesktopSearch,
  beforeLoad: () => ensureSession(),
  component: PasskeySignInPage,
});

// ---------------------------------------------------------------------------
// Workspace: server rail + channel sidebar + page.

const workspaceLayout = createRoute({
  getParentRoute: () => rootRoute,
  id: "workspace",
  beforeLoad: requireUser,
  component: WorkspaceLayout,
  notFoundComponent: NotFound,
});

const indexRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/",
  component: WorkspaceIndexPage,
});

const serverRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/s/$serverId",
  component: ServerPage,
});

// `?m=` opens a conversation at a message (GEL-310). It is taken on arrival:
// the pane is asked to show the message, and the address drops it, so a
// reload, the last place and the feedback page see the conversation alone.
const channelRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/s/$serverId/c/$channelId",
  validateSearch: validateConversationSearch,
  beforeLoad: ({ params, search, location }) => {
    if (!search.m) return;
    requestMessageJump({ channelId: params.channelId, messageId: search.m });
    throw redirect({
      to: "/s/$serverId/c/$channelId",
      params,
      search: {},
      hash: location.hash,
      replace: true,
    });
  },
  component: ChannelPage,
});

const serverSettingsRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/s/$serverId/settings",
  component: () => (
    <ServerSettings.Component fallback={<MainSkeleton kind="list" />} />
  ),
});

const whiteboardRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/s/$serverId/whiteboard",
  component: WhiteboardPage,
});

// Personal settings live in the workspace too: the rail stays, and the
// sidebar becomes the list of settings areas.
const userSettingsRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/settings",
  beforeLoad: () => {
    // Phones get the list of areas; wider screens show it in the sidebar.
    if (!settingsListFirst())
      throw redirect({
        to: "/settings/$area",
        params: { area: DEFAULT_SETTINGS_AREA },
        replace: true,
      });
  },
  component: SettingsListPage,
});

const userSettingsAreaRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/settings/$area",
  beforeLoad: ({ params, location }) => {
    const place = settingsPlace(params.area, location.hash);
    if (!place) throw notFound();
    // Old ids forward with what the link carries, such as
    // `?connected=google` after linking a provider.
    if (place.area !== params.area || place.part !== location.hash)
      throw redirect({
        to: "/settings/$area",
        params: { area: place.area },
        search: location.search,
        hash: place.part || undefined,
        replace: true,
      });
    // Only Feedback waits: it exists while the instance takes feedback.
    if (place.area === "feedback") return requireFeedback();
  },
  component: UserSettingsPage,
});

const dmIndexRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/d",
  component: DmIndexPage,
});

const dmRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/d/$channelId",
  validateSearch: validateConversationSearch,
  beforeLoad: ({ params, search, location }) => {
    if (!search.m) return;
    requestMessageJump({ channelId: params.channelId, messageId: search.m });
    throw redirect({
      to: "/d/$channelId",
      params,
      search: {},
      hash: location.hash,
      replace: true,
    });
  },
  component: DmChannelPage,
});

// Static segments win over `$channelId` (#563).
const friendsRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/d/friends",
  validateSearch: validateFriendsSearch,
  component: function FriendsRoute() {
    return <FriendsPage {...friendsRoute.useSearch()} />;
  },
});

// The requests moved to "Leute"; the push of a message request and old links
// lead here.
const dmRequestsRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/d/requests",
  beforeLoad: () => {
    throw redirect({ to: "/d/friends", search: {}, replace: true });
  },
});

/** The operators' official messages (GEL-191): read-only. */
const operatorMessagesRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/d/operator",
  component: OperatorConversationPage,
});

/**
 * Guard for the operator area: anyone who is not an operator, and every
 * unknown page, gets "not found", so the area is not confirmed to exist.
 */
async function requireOperator(page?: string) {
  await ensureSession();
  if (!useSession.getState().operator) throw notFound();
  if (page !== undefined && !isOperatorPage(page)) throw notFound();
}

const operatorRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/operator",
  beforeLoad: async () => {
    await requireOperator();
    throw redirect({
      to: "/operator/$page",
      params: { page: DEFAULT_OPERATOR_PAGE },
      replace: true,
    });
  },
});

const operatorPageRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/operator/$page",
  validateSearch: validateOperatorSearch,
  beforeLoad: ({ params }) => requireOperator(params.page),
  component: function OperatorPageRoute() {
    const { page } = operatorPageRoute.useParams();
    const { q, entry, server } = operatorPageRoute.useSearch();
    return isOperatorPage(page) ? (
      <OperatorArea.Component
        page={page}
        q={q}
        entry={entry}
        server={server}
        fallback={<MainSkeleton kind="list" />}
      />
    ) : null;
  },
});

// The operator area's address until GEL-257. Operator mails already sent
// link there, so old addresses forward for good, behind the same guard.
const oldOperatorRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/betrieb",
  beforeLoad: async ({ location }) => {
    await requireOperator();
    throw redirect({
      to: "/operator",
      search: location.search,
      hash: location.hash,
      replace: true,
    });
  },
});

const oldOperatorPageRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/betrieb/$page",
  beforeLoad: async ({ params, location }) => {
    await requireOperator();
    const page = oldOperatorPage(params.page);
    if (!page) throw notFound();
    throw redirect({
      to: "/operator/$page",
      params: { page },
      search: location.search,
      hash: location.hash,
      replace: true,
    });
  },
});

/** The directory "Entdecken" exists only while the instance runs one. */
async function requireDirectory() {
  await ensureSession();
  const stamp = takeStamp();
  if (!stamp) return;
  const status = await ensureDirectoryStatus(queryClient, stamp);
  if (!status.enabled) throw notFound();
}

/** Einstellungen → Feedback exists only while the instance takes feedback. */
async function requireFeedback() {
  await ensureSession();
  const stamp = takeStamp();
  if (!stamp) return;
  const status = await ensureFeedbackStatus(queryClient, stamp);
  if (!status.enabled) throw notFound();
}

const discoverRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/discover",
  validateSearch: validateDiscoverSearch,
  beforeLoad: requireDirectory,
  component: function DiscoverRoute() {
    const { q, lang, topic } = discoverRoute.useSearch();
    return <DiscoverPage q={q} lang={lang} topic={topic} />;
  },
});

/** One's own requests to join, also while the directory is off. */
const ownRequestsRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/join-requests",
  component: OwnRequestsPage,
});

/** What another app shared to the installed app; the service worker leads
 * here (public/sw.js). */
const shareRoute = createRoute({
  getParentRoute: () => workspaceLayout,
  path: "/share",
  validateSearch: ({ failed }: Record<string, unknown>): { failed?: true } =>
    failed === true ? { failed } : {},
  component: function ShareRoute() {
    return <SharePage {...shareRoute.useSearch()} />;
  },
});

/** Any address the app does not know. A route of its own, so that the session
 * is known before the page chooses its frame. */
const unknownRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "$",
  staticData: { bare: true },
  beforeLoad: () => ensureSession(),
  component: NotFoundPage,
});

const routeTree = rootRoute.addChildren([
  unknownRoute,
  profileRoute,
  approveDeviceRoute,
  friendLinkRoute,
  authLayout.addChildren([
    loginRoute,
    registerRoute,
    forgotPasswordRoute,
    resetPasswordRoute,
    verifyEmailRoute,
    confirmEmailRoute,
    inviteRoute,
    templateRoute,
    signInNameRoute,
    signInCodeRoute,
    passkeySignInRoute,
  ]),
  workspaceLayout.addChildren([
    indexRoute,
    serverRoute,
    channelRoute,
    serverSettingsRoute,
    whiteboardRoute,
    userSettingsRoute,
    userSettingsAreaRoute,
    dmIndexRoute,
    friendsRoute,
    dmRequestsRoute,
    operatorMessagesRoute,
    dmRoute,
    operatorRoute,
    operatorPageRoute,
    oldOperatorRoute,
    oldOperatorPageRoute,
    discoverRoute,
    ownRequestsRoute,
    shareRoute,
  ]),
]);

export const router = createRouter({
  routeTree,
  // Only the very first navigation waits on the bootstrap request. The
  // placeholder carries on the static splash, and fades in elsewhere.
  defaultPendingComponent: AppPlaceholder,
  defaultPendingMs: 0,
  // The router keeps a shown pending component for 500 ms by default, which
  // left every cold start blank long after the bootstrap request finished.
  defaultPendingMinMs: 0,
  defaultNotFoundComponent: NotFoundPage,
  defaultErrorComponent: RouteErrorPage,
});

// "/" reopens the server or DM the user was in last, settings close to the
// page they were opened from, and the quick switcher leads back to the
// conversations opened last.
router.subscribe("onResolved", ({ toLocation }) => {
  recordSettingsOrigin(toLocation.pathname, toLocation.href);
  const userId = currentUserId();
  const place = placeFromPath(toLocation.pathname);
  if (userId && place) useLastPlace.getState().remember(userId, place);
  const conversation = conversationFromPath(toLocation.pathname);
  if (userId && conversation)
    useRecentPlaces.getState().visit(userId, conversation);
});

// A session check that succeeds after failing runs the guards again, so a
// page shown while the identity was unknown is checked against it.
useSessionProblems.subscribe((now, before) => {
  if (before.bootstrap !== null && now.bootstrap === null)
    void router.invalidate();
});

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
  interface StaticDataRouteOption {
    /** A front-door page: no app header above it. */
    bare?: boolean;
  }
}
