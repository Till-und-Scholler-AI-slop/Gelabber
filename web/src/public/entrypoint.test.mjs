// The container's publishing step for the public pages
// (docker-entrypoint.d/50-gelabber-public-pages.sh), run on the templates
// render.tsx writes, as the image runs it at start.
/* global URL, process */
import { execFileSync } from "node:child_process";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, beforeAll, describe, expect, it } from "vitest";

import { renderPublicTemplates } from "./render.tsx";

const script = fileURLToPath(
  new URL(
    "../../docker-entrypoint.d/50-gelabber-public-pages.sh",
    import.meta.url,
  ),
);

/** How long one run of the script may take before it counts as hung. It
 * takes well under a second; the limit is for a busy machine. */
const SCRIPT_LIMIT_MS = 20_000;
/** A test runs the script at most four times: room for five limits, so a
 * slow machine cannot fail a test by the clock alone, while a hung script
 * fails by name after SCRIPT_LIMIT_MS. */
const TEST_LIMIT_MS = 5 * SCRIPT_LIMIT_MS;

/** Runs the script; throws on any exit code but 0, and names the script when
 * it runs past SCRIPT_LIMIT_MS. */
function runScript(options) {
  try {
    return execFileSync("sh", [script], {
      ...options,
      timeout: SCRIPT_LIMIT_MS,
    });
  } catch (error) {
    if (error.code === "ETIMEDOUT")
      throw new Error(`${script} still ran after ${SCRIPT_LIMIT_MS / 1000} s`, {
        cause: error,
      });
    throw error;
  }
}

const OPERATOR = {
  GELABBER_OPERATOR_NAME: "Erika Mustermann",
  GELABBER_OPERATOR_STREET: "Musterstraße 1",
  GELABBER_OPERATOR_CITY: "12345 Musterstadt",
  GELABBER_OPERATOR_EMAIL: "kontakt@example.org",
};

let root;
let templates;

beforeAll(() => {
  root = mkdtempSync(join(tmpdir(), "gelabber-public-"));
  templates = join(root, "templates");
  for (const { file, html } of renderPublicTemplates({
    themesCss: "/assets/themes-test.css",
    publicCss: "/assets/public-test.css",
    landingCss: "/assets/landing-test.css",
    earlyScript: "/assets/early-test.js",
    landingScript: "/assets/main-test.js",
  })) {
    mkdirSync(dirname(join(templates, file)), { recursive: true });
    writeFileSync(join(templates, file), html);
  }
});

afterAll(() => rmSync(root, { recursive: true, force: true }));

/** Runs the script with these values and operator texts; what it wrote. */
function publish(values = {}, texts = {}) {
  const run = mkdtempSync(join(root, "run-"));
  const legal = join(run, "legal");
  mkdirSync(legal);
  for (const [name, text] of Object.entries(texts))
    writeFileSync(join(legal, name), text);
  const out = join(run, "out");
  const map = join(run, "nginx", "public", "landing.map");
  const env = {
    PATH: process.env.PATH,
    GELABBER_PUBLIC_TEMPLATES: templates,
    GELABBER_PUBLIC_OUT: out,
    GELABBER_LEGAL_DIR: legal,
    GELABBER_LANDING_MAP: map,
    ...values,
  };
  const log = runScript({ env, encoding: "utf8" });
  const read = (file) =>
    existsSync(join(out, file)) ? readFileSync(join(out, file), "utf8") : null;
  const files = (dir) =>
    existsSync(join(out, dir)) ? readdirSync(join(out, dir)).sort() : [];
  const { help, ...json } = JSON.parse(read("public-pages.json"));
  return {
    log,
    read,
    /** What depends on the operator; the help pages and the page on
     * accessibility never do. */
    files: [
      ...files("de").map((f) => `de/${f}`),
      ...files("en").map((f) => `en/${f}`),
    ].filter(
      (file) =>
        !/^(de\/(hilfe|barrierefreiheit)|en\/(help|accessibility))/.test(file),
    ),
    json,
    help,
    map: existsSync(map) ? readFileSync(map, "utf8") : null,
  };
}

/** A copy of the templates, to break one of them. */
function brokenTemplates() {
  const broken = mkdtempSync(join(root, "broken-templates-"));
  cpSync(templates, broken, { recursive: true });
  return broken;
}

/** Nothing of the template's format is left on a published page. A value's
 * key is what the script's fill() takes for one; `docker stats` on the
 * landing page has a `{{.Name}}` that is none. */
function expectFilled(html) {
  expect(html).not.toMatch(
    /\{\{[A-Z][A-Z0-9_]*\}\}|<!--if:|<!--end:|<!--gelabber:fragment/,
  );
}

const onPosix = describe.skipIf(process.platform === "win32");

onPosix("public pages at start", { timeout: TEST_LIMIT_MS }, () => {
  it("publishes nothing by default, and keeps crawlers out", () => {
    const result = publish();
    expect(result.files).toEqual([]);
    expect(result.map).toBeNull();
    expect(result.json).toEqual({ version: 1, landing: false, legal: {} });
    expect(result.read("robots.txt")).toBe("User-agent: *\nDisallow: /\n");
    expect(result.read("sitemap.xml")).toBeNull();
    expect(result.log).toMatch(/the imprint page is not published/);
    expect(result.log).toMatch(/the privacy page is not published/);
    expect(result.log).toMatch(/the terms page is not published/);
    expect(result.log).toContain('(deploy/README.md, "Public pages")');
  });

  describe("the help pages (GEL-206)", () => {
    const HELP_FILES = [
      "de/hilfe.html",
      "de/hilfe/mikrofon.html",
      "de/hilfe/live.html",
      "de/hilfe/einladungen.html",
      "en/help.html",
      "en/help/microphone.html",
      "en/help/go-live.html",
      "en/help/invites.html",
    ];

    it("are published without any value of the operator", () => {
      const result = publish();
      for (const file of HELP_FILES) {
        const html = result.read(file);
        expect(html, file).toContain("<h1>");
        expectFilled(html);
      }
      // The desktop app reads the address there.
      expect(result.help).toEqual({ de: "/de/hilfe", en: "/en/help" });
    });

    it("are left out together, and unnamed, when one cannot be written", () => {
      const broken = brokenTemplates();
      rmSync(join(broken, "en", "help", "invites.html"));
      const result = publish({
        GELABBER_LANDING: "true",
        APP_PUBLIC_URL: "https://gelabber.example.org",
        GELABBER_PUBLIC_TEMPLATES: broken,
      });
      for (const file of HELP_FILES) expect(result.read(file), file).toBeNull();
      expect(result.help).toBeUndefined();
      expect(result.read("sitemap.xml")).not.toMatch(/hilfe|help/);
      expect(result.log).toMatch(/cannot write the help pages/);
      expect(result.json.landing).toBe(true);
    });
  });

  describe("the page on accessibility (GEL-255)", () => {
    const FILES = ["de/barrierefreiheit.html", "en/accessibility.html"];

    it("is published without any value of the operator", () => {
      const result = publish();
      for (const file of FILES) {
        const html = result.read(file);
        expect(html, file).toContain("<h1>");
        expect(html, file).not.toMatch(/\/(feedback|impressum|imprint)"/);
        expectFilled(html);
      }
    });

    it("links the feedback form and the legal pages once they are published", () => {
      const html = publish({
        ...OPERATOR,
        GELABBER_LANDING: "true",
        GELABBER_ACCOUNT_MAIL: "on",
        GELABBER_FEEDBACK_OPERATORS: "on",
      }).read("de/barrierefreiheit.html");
      expect(html).toContain('<a href="/de/feedback">Feedback-Formular</a>');
      expect(html).toContain('<a href="/de/impressum">');
    });

    it("cannot be replaced by a text of the operator", () => {
      const result = publish(
        {},
        { "accessibility.de.html": "<p>Eigener Text</p>" },
      );
      expect(result.read(FILES[0])).toBe(publish().read(FILES[0]));
    });

    it("stays out of the sitemap when it cannot be written", () => {
      const broken = brokenTemplates();
      rmSync(join(broken, "en", "accessibility.html"));
      const result = publish({
        GELABBER_LANDING: "true",
        APP_PUBLIC_URL: "https://gelabber.example.org",
        GELABBER_PUBLIC_TEMPLATES: broken,
      });
      for (const file of FILES) expect(result.read(file), file).toBeNull();
      expect(result.read("sitemap.xml")).not.toMatch(
        /barrierefreiheit|accessibility/,
      );
      expect(result.log).toMatch(/cannot write the page on accessibility/);
    });
  });

  it("turns the landing page on with GELABBER_LANDING=TRUE", () => {
    const result = publish({ GELABBER_LANDING: "TRUE" });
    expect(result.files).toEqual(["de/index.html", "en/index.html"]);
    expect(result.map).toBe('"" 1;\n');
    expect(result.json).toEqual({ version: 1, landing: true, legal: {} });
    for (const file of result.files) expectFilled(result.read(file));
    expect(result.read("de/index.html")).toContain(
      'href="https://github.com/Till-und-Scholler-AI-slop/Gelabber"',
    );
    expect(result.read("en/index.html")).toContain(
      'href="https://github.com/Till-und-Scholler-AI-slop/Gelabber/blob/main/deploy/README.md"',
    );
    expect(result.log).toMatch(/published without an Impressum/);
  });

  it("leaves the Impressum out while a required value is missing", () => {
    const result = publish({
      ...OPERATOR,
      GELABBER_OPERATOR_STREET: "",
      GELABBER_OPERATOR_EMAIL: "  ",
      GELABBER_LANDING: "true",
    });
    expect(result.files).toEqual(["de/index.html", "en/index.html"]);
    expect(result.json.legal).toEqual({});
    expect(result.log).toMatch(
      /the imprint page is not published: missing GELABBER_OPERATOR_STREET GELABBER_OPERATOR_EMAIL /,
    );
    expect(result.read("de/index.html")).not.toContain("/de/impressum");
  });

  it("publishes the Impressum from the operator's values", () => {
    const result = publish(OPERATOR);
    expect(result.files).toEqual(["de/impressum.html", "en/imprint.html"]);
    const html = result.read("de/impressum.html");
    expectFilled(html);
    expect(html).toContain(
      "<p>Erika Mustermann<br/>Musterstraße 1<br/>12345 Musterstadt</p>",
    );
    expect(html).toContain(
      '<a href="mailto:kontakt@example.org">kontakt@example.org</a>',
    );
    // GELABBER_CONTENT_RESPONSIBLE and GELABBER_REPORT_EMAIL fall back.
    expect(html).toContain(
      "<p>Erika Mustermann, Musterstraße 1, 12345 Musterstadt</p>",
    );
    expect(html.match(/mailto:kontakt@example\.org/g)).toHaveLength(2);
    // No phone: the line is gone.
    expect(html).not.toContain("Telefon");
    expect(html).toContain('<div class="legal-text" lang="de">');
    expect(html).not.toContain('class="legal-notice"');
    expect(result.read("en/imprint.html")).not.toContain("Phone");
  });

  it("shows the phone, the responsible person and the report address when given", () => {
    const html = publish({
      ...OPERATOR,
      GELABBER_OPERATOR_PHONE: "+49 30 123456",
      GELABBER_CONTENT_RESPONSIBLE: "Max Muster, Weg 2, 54321 Ort",
      GELABBER_REPORT_EMAIL: "melden@example.org",
    }).read("de/impressum.html");
    expect(html).toContain("Telefon: +49 30 123456");
    expect(html).toContain("<p>Max Muster, Weg 2, 54321 Ort</p>");
    expect(html).toContain('href="mailto:melden@example.org"');
  });

  it("escapes every value, and never breaks on & < > \" ' \\", () => {
    const nasty = `A & B <i>"x"</i> 'y' \\n \\& & {{GELABBER_OPERATOR_EMAIL}}`;
    const result = publish({
      ...OPERATOR,
      GELABBER_OPERATOR_NAME: nasty,
      GELABBER_LANDING: "true",
      GELABBER_SOURCE_URL: "https://example.org/code?a=1&b=2",
    });
    const html = result.read("en/imprint.html");
    expect(html).toContain(
      "<p>A &amp; B &lt;i&gt;&quot;x&quot;&lt;/i&gt; &#39;y&#39; \\n \\&amp; &amp; {{GELABBER_OPERATOR_EMAIL}}<br/>",
    );
    expect(html).not.toContain("<i>");
    expect(result.read("en/index.html")).toContain(
      'href="https://example.org/code?a=1&amp;b=2"',
    );
  });

  it("serves a text that exists in one language under both, with a notice", () => {
    const text = "<h2>Verantwortliche Stelle</h2>\n<p>{{KEPT}} &amp; so</p>\n";
    const result = publish({}, { "privacy.de.html": text });
    expect(result.files).toEqual(["de/datenschutz.html", "en/privacy.html"]);
    const en = result.read("en/privacy.html");
    expect(en).toContain(
      '<p class="legal-notice">This text is only available in German.</p>',
    );
    // The operator's text goes in as it is.
    expect(en).toContain(`<div class="legal-text" lang="de">\n${text}</div>`);
    const de = result.read("de/datenschutz.html");
    expect(de).not.toContain('class="legal-notice"');
    expect(de).toContain(`<div class="legal-text" lang="de">\n${text}</div>`);
    expect(result.json.legal).toEqual({
      privacy: { de: "/de/datenschutz", en: "/en/privacy" },
    });
  });

  it("takes each language's own text when both exist, and skips empty files", () => {
    const result = publish(
      {},
      {
        "terms.de.html": "<p>Deutsch</p>\n",
        "terms.en.html": "<p>English</p>\n",
        "privacy.en.html": "",
      },
    );
    expect(result.files).toEqual([
      "de/nutzungsbedingungen.html",
      "en/terms.html",
    ]);
    expect(result.read("de/nutzungsbedingungen.html")).toContain(
      '<div class="legal-text" lang="de">\n<p>Deutsch</p>\n</div>',
    );
    expect(result.read("en/terms.html")).toContain(
      '<div class="legal-text" lang="en">\n<p>English</p>\n</div>',
    );
    expect(result.log).toMatch(/the privacy page is not published/);
  });

  it("links only the published legal pages", () => {
    const result = publish(
      { ...OPERATOR, GELABBER_LANDING: "true" },
      { "terms.en.html": "<p>Terms</p>\n" },
    );
    const landing = result.read("de/index.html");
    expect(landing).toContain('<a href="/de/impressum">');
    expect(landing).toContain('<a href="/de/nutzungsbedingungen">');
    expect(landing).not.toContain("/de/datenschutz");
    const terms = result.read("de/nutzungsbedingungen.html");
    expectFilled(terms);
    expect(terms).not.toContain("/de/datenschutz");
    expect(terms).toContain(
      '<p class="legal-notice">Dieser Text liegt nur auf Englisch vor.</p>',
    );
  });

  it("uses no link value that is not an address or an http(s) URL", () => {
    const result = publish({
      ...OPERATOR,
      GELABBER_LANDING: "true",
      GELABBER_REPORT_EMAIL: "melden@example.org?cc=a@b",
      GELABBER_SOURCE_URL: "javascript:alert(1)",
      GELABBER_OPERATOR_GUIDE_URL: "http://guide.example.org/",
      APP_PUBLIC_URL: "gelabber.example.org",
    });
    const landing = result.read("en/index.html");
    expect(landing).not.toContain("javascript:");
    expect(landing).toContain(
      'href="https://github.com/Till-und-Scholler-AI-slop/Gelabber"',
    );
    expect(landing).toContain('href="http://guide.example.org/"');
    expect(landing).not.toContain('rel="canonical"');
    expect(result.read("sitemap.xml")).toBeNull();
    const imprint = result.read("en/imprint.html");
    expect(imprint).not.toContain("?cc=");
    expect(imprint.match(/mailto:kontakt@example\.org/g)).toHaveLength(2);
    for (const name of [
      "GELABBER_REPORT_EMAIL is not an email address",
      "GELABBER_SOURCE_URL is not an http(s):// URL",
      "APP_PUBLIC_URL is not an http(s):// URL",
    ])
      expect(result.log).toContain(name);
    expect(result.log).not.toContain("GELABBER_OPERATOR_GUIDE_URL");

    const operator = publish({
      ...OPERATOR,
      GELABBER_OPERATOR_EMAIL: "kontakt@example.org?bcc=a@b",
    });
    expect(operator.files).toEqual([]);
    expect(operator.log).toMatch(
      /the imprint page is not published: missing GELABBER_OPERATOR_EMAIL /,
    );
  });

  // GEL-308: the card "Server antwortet nicht" links it.
  it("names a status address in public-pages.json, written as JSON can read it", () => {
    const url = "https://status.example.org/gelabber?view=1&x=%20";
    const result = publish({ GELABBER_STATUS_URL: ` ${url} ` });
    expect(result.json).toEqual({
      version: 1,
      landing: false,
      legal: {},
      status_url: url,
    });
    expect(result.log).toContain(`the app links the status page ${url}`);
    // Beside published pages too.
    expect(
      publish({ ...OPERATOR, GELABBER_STATUS_URL: url }).json,
    ).toMatchObject({
      legal: { imprint: expect.any(Object) },
      status_url: url,
    });
  });

  it("leaves out a status address that is not a plain http(s) URL", () => {
    for (const value of [
      "javascript:alert(1)",
      "status.example.org",
      'https://status.example.org/"}, "landing": true, "x": "',
      "https://status.example.org/a\\b",
      "https://status.example.org/a b",
      "https://status.example.org/\tb",
      "https://stätus.example.org/",
    ]) {
      const result = publish({ GELABBER_STATUS_URL: value });
      expect(result.json, value).toEqual({
        version: 1,
        landing: false,
        legal: {},
      });
      expect(result.log, value).toContain(
        "warning: GELABBER_STATUS_URL is not an http(s):// URL",
      );
    }
    expect(publish().log).not.toContain("status");
  });

  it("links no legal page that could not be written", () => {
    // A broken privacy template makes its render fail after the flags are set.
    const broken = brokenTemplates();
    writeFileSync(join(broken, "en", "privacy.html"), "<!--end:X-->\n");
    const result = publish(
      {
        ...OPERATOR,
        GELABBER_LANDING: "true",
        GELABBER_PUBLIC_TEMPLATES: broken,
      },
      { "privacy.en.html": "<p>p</p>", "terms.en.html": "<p>t</p>" },
    );
    expect(result.log).toMatch(/cannot write the privacy page/);
    expect(result.files).toEqual([
      "de/impressum.html",
      "de/index.html",
      "de/nutzungsbedingungen.html",
      "en/imprint.html",
      "en/index.html",
      "en/terms.html",
    ]);
    for (const file of result.files) {
      expect(result.read(file)).not.toContain("/de/datenschutz");
      expect(result.read(file)).not.toContain("/en/privacy");
    }
    expect(result.read("de/index.html")).toContain(
      '<a href="/de/nutzungsbedingungen">',
    );
    expect(Object.keys(result.json.legal)).toEqual(["imprint", "terms"]);
  });

  it("describes what it published in public-pages.json, robots.txt and sitemap.xml", () => {
    const result = publish(
      {
        ...OPERATOR,
        GELABBER_LANDING: "true",
        APP_PUBLIC_URL: "https://gelabber.example.org/",
      },
      { "privacy.en.html": "<p>p</p>", "terms.de.html": "<p>t</p>" },
    );
    expect(result.json).toEqual({
      version: 1,
      landing: true,
      legal: {
        imprint: { de: "/de/impressum", en: "/en/imprint" },
        privacy: { de: "/de/datenschutz", en: "/en/privacy" },
        terms: { de: "/de/nutzungsbedingungen", en: "/en/terms" },
      },
    });
    expect(result.files).toHaveLength(8);
    for (const file of result.files) expectFilled(result.read(file));
    expect(result.read("en/index.html")).toContain(
      '<link rel="canonical" href="https://gelabber.example.org/en/">',
    );
    const robots = result.read("robots.txt").split("\n");
    for (const line of [
      "User-agent: *",
      "Allow: /$",
      "Allow: /de/",
      "Allow: /en/",
      "Allow: /de/datenschutz",
      "Allow: /en/terms",
      "Disallow: /login",
      "Disallow: /invite/",
      "Disallow: /api/",
      "Disallow: /ws",
      "Sitemap: https://gelabber.example.org/sitemap.xml",
    ])
      expect(robots).toContain(line);
    expect(robots).not.toContain("Disallow: /");
    const sitemap = result.read("sitemap.xml");
    expect(sitemap).toContain(
      '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">',
    );
    expect(
      [...sitemap.matchAll(/<loc>([^<]*)<\/loc>/g)].map(([, loc]) => loc),
    ).toEqual([
      "https://gelabber.example.org/de/",
      "https://gelabber.example.org/en/",
      "https://gelabber.example.org/de/impressum",
      "https://gelabber.example.org/en/imprint",
      "https://gelabber.example.org/de/datenschutz",
      "https://gelabber.example.org/en/privacy",
      "https://gelabber.example.org/de/nutzungsbedingungen",
      "https://gelabber.example.org/en/terms",
      "https://gelabber.example.org/de/hilfe",
      "https://gelabber.example.org/de/hilfe/mikrofon",
      "https://gelabber.example.org/de/hilfe/live",
      "https://gelabber.example.org/de/hilfe/einladungen",
      "https://gelabber.example.org/en/help",
      "https://gelabber.example.org/en/help/microphone",
      "https://gelabber.example.org/en/help/go-live",
      "https://gelabber.example.org/en/help/invites",
      "https://gelabber.example.org/de/barrierefreiheit",
      "https://gelabber.example.org/en/accessibility",
    ]);
  });

  it("leaves the absolute links and the sitemap out without APP_PUBLIC_URL", () => {
    const result = publish({ GELABBER_LANDING: "true" });
    expect(result.read("en/index.html")).not.toContain('rel="canonical"');
    expect(result.read("robots.txt")).not.toContain("Sitemap:");
    expect(result.read("sitemap.xml")).toBeNull();
  });

  it("clears what the last start published", () => {
    const run = mkdtempSync(join(root, "again-"));
    const env = {
      PATH: process.env.PATH,
      GELABBER_PUBLIC_TEMPLATES: templates,
      GELABBER_PUBLIC_OUT: join(run, "out"),
      GELABBER_LEGAL_DIR: join(run, "legal"),
      GELABBER_LANDING_MAP: join(run, "landing.map"),
      APP_PUBLIC_URL: "https://gelabber.example.org",
      ...OPERATOR,
    };
    runScript({ env: { ...env, GELABBER_LANDING: "true" } });
    expect(existsSync(join(run, "landing.map"))).toBe(true);
    runScript({ env });
    expect(existsSync(join(run, "landing.map"))).toBe(false);
    expect(existsSync(join(run, "out", "de", "index.html"))).toBe(false);
    expect(existsSync(join(run, "out", "sitemap.xml"))).toBe(false);
    expect(existsSync(join(run, "out", "de", "impressum.html"))).toBe(true);
  });

  it("never fails the container, even without templates or a writable folder", () => {
    const run = mkdtempSync(join(root, "broken-"));
    writeFileSync(join(run, "file"), "");
    const env = {
      PATH: process.env.PATH,
      GELABBER_PUBLIC_TEMPLATES: join(run, "none"),
      GELABBER_LEGAL_DIR: join(run, "none"),
      GELABBER_LANDING_MAP: join(run, "landing.map"),
      GELABBER_LANDING: "true",
      ...OPERATOR,
    };
    const log = runScript({
      env: { ...env, GELABBER_PUBLIC_OUT: join(run, "out") },
      encoding: "utf8",
    });
    expect(log).toMatch(/no landing page template/);
    expect(log).toMatch(
      /the imprint page is not published: its templates are missing/,
    );
    expect(existsSync(join(run, "landing.map"))).toBe(false);
    expect(
      JSON.parse(readFileSync(join(run, "out", "public-pages.json"), "utf8")),
    ).toEqual({ version: 1, landing: false, legal: {} });
    // A file where the folder should be.
    expect(
      runScript({
        env: { ...env, GELABBER_PUBLIC_OUT: join(run, "file", "out") },
        encoding: "utf8",
      }),
    ).toMatch(/cannot write/);
  });
  describe("the feedback form (#542)", () => {
    const ON = {
      GELABBER_LANDING: "true",
      GELABBER_ACCOUNT_MAIL: "on",
      GELABBER_FEEDBACK_OPERATORS: "on",
    };
    const FEEDBACK_FILES = [
      "de/feedback.html",
      "de/feedback/abgelaufen.html",
      "de/feedback/danke.html",
      "de/feedback/fehler.html",
      "de/feedback/gesendet.html",
      "en/feedback.html",
      "en/feedback/error.html",
      "en/feedback/expired.html",
      "en/feedback/sent.html",
      "en/feedback/thanks.html",
    ];
    const written = (result) =>
      FEEDBACK_FILES.filter((file) => result.read(file) !== null);

    it("is published with the landing page, account mail and operators", () => {
      const result = publish(
        {
          ...ON,
          ...OPERATOR,
          APP_PUBLIC_URL: "https://gelabber.example.org",
        },
        { "privacy.de.html": "<p>p</p>" },
      );
      expect(written(result)).toEqual(FEEDBACK_FILES);
      for (const file of FEEDBACK_FILES) expectFilled(result.read(file));
      // The form links the privacy page while it is published.
      expect(result.read("de/feedback.html")).toContain(
        '<a href="/de/datenschutz">Datenschutz</a>',
      );
      expect(result.read("en/feedback/sent.html")).toContain(
        '<a href="/en/feedback">send the form again</a>',
      );
      expect(result.log).not.toMatch(/feedback form is not published/);
      expect(result.log.trim().split("\n").at(-1)).toMatch(
        /published: imprint privacy feedback$/,
      );
      // public-pages.json and the sitemap stay as they were.
      expect(Object.keys(result.json)).toEqual(["version", "landing", "legal"]);
      expect(result.read("sitemap.xml")).not.toContain("feedback");
    });

    it("is linked from the landing page and every legal page while it is published", () => {
      const on = publish(
        { ...ON, ...OPERATOR },
        { "terms.en.html": "<p>t</p>" },
      );
      for (const [file, href] of [
        ["de/index.html", "/de/feedback"],
        ["en/index.html", "/en/feedback"],
        ["de/impressum.html", "/de/feedback"],
        ["en/terms.html", "/en/feedback"],
      ])
        expect(on.read(file), file).toContain(`<a href="${href}">Feedback</a>`);
      expect(on.read("de/feedback.html")).not.toContain("/de/datenschutz");

      const off = publish(
        { ...ON, ...OPERATOR, GELABBER_FEEDBACK_OPERATORS: "" },
        { "terms.en.html": "<p>t</p>" },
      );
      expect(written(off)).toEqual([]);
      for (const file of off.files)
        if (file.endsWith(".html"))
          expect(off.read(file), file).not.toContain("/feedback");
    });

    it.each([
      ["GELABBER_LANDING", "the landing page is off"],
      ["GELABBER_ACCOUNT_MAIL", "GELABBER_ACCOUNT_MAIL is empty"],
      ["GELABBER_FEEDBACK_OPERATORS", "GELABBER_FEEDBACK_OPERATORS is empty"],
    ])("is not published without %s, and says why", (key, reason) => {
      const result = publish({ ...ON, [key]: " " });
      expect(written(result)).toEqual([]);
      expect(result.log).toContain(
        `the feedback form is not published: ${reason} (deploy/README.md, "Public pages")`,
      );
      expect(result.log).not.toMatch(/published:.*feedback/);
    });

    it("names every missing part at once", () => {
      expect(publish().log).toContain(
        "the feedback form is not published: the landing page is off, GELABBER_ACCOUNT_MAIL is empty, GELABBER_FEEDBACK_OPERATORS is empty (",
      );
    });

    it("is not published while a template is missing", () => {
      const broken = brokenTemplates();
      rmSync(join(broken, "en", "feedback", "thanks.html"));
      const result = publish({ ...ON, GELABBER_PUBLIC_TEMPLATES: broken });
      expect(written(result)).toEqual([]);
      expect(result.log).toMatch(
        /the feedback form is not published: its templates are missing in /,
      );
      expect(result.read("de/index.html")).not.toContain("/de/feedback");
    });

    it("is dropped, and unlinked, when it cannot be written", () => {
      const broken = brokenTemplates();
      writeFileSync(
        join(broken, "de", "feedback", "danke.html"),
        "<!--end:X-->\n",
      );
      const result = publish({
        ...ON,
        ...OPERATOR,
        GELABBER_PUBLIC_TEMPLATES: broken,
      });
      expect(result.log).toMatch(/cannot write the feedback form/);
      expect(written(result)).toEqual([]);
      expect(result.files).not.toContain("de/feedback");
      for (const file of result.files)
        expect(result.read(file), file).not.toContain("/feedback");
    });

    it("is dropped, and unlinked, when the landing page cannot be written", () => {
      const broken = brokenTemplates();
      writeFileSync(join(broken, "en", "index.html"), "<!--end:X-->\n");
      const result = publish({
        ...ON,
        ...OPERATOR,
        GELABBER_PUBLIC_TEMPLATES: broken,
      });
      expect(result.log).toMatch(/cannot write the landing page/);
      expect(result.files).not.toContain("de/index.html");
      expect(written(result)).toEqual([]);
      for (const file of result.files)
        expect(result.read(file), file).not.toContain("/feedback");
      expect(result.log.trim().split("\n").at(-1)).toMatch(
        /published: imprint$/,
      );
    });

    it("keeps crawlers off the form while the landing page is on", () => {
      const robots = publish(ON).read("robots.txt").split("\n");
      expect(robots).toContain("Disallow: /de/feedback");
      expect(robots).toContain("Disallow: /en/feedback");
      expect(robots).not.toContain("Allow: /de/feedback");
      // Also when the form itself is off.
      expect(
        publish({ GELABBER_LANDING: "true" }).read("robots.txt"),
      ).toContain("Disallow: /en/feedback\n");
    });
  });
});
