// A text attachment at full length (GEL-128): numbered lines in colour, or
// a Markdown file as the chat draws it.

import { useMemo, useState, type CSSProperties } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { attachmentDownloadUrl } from "../messages/api.ts";
import { CodeText } from "../messages/CodeText.tsx";
import { codeTokens } from "../messages/codeTokens.ts";
import { MessageContent } from "../messages/MessageContent.tsx";
import {
  fileLanguage,
  textLines,
  tokenLines,
} from "../messages/textPreview.ts";
import { DownloadLink } from "./Attachments.tsx";
import { Modal } from "./Modal.tsx";
import type { TextFile } from "./openViewer.ts";
import { buttonClass } from "./ui/buttonClass.ts";
import { ChipGroup } from "./ui/ChipGroup.tsx";
import { Switch } from "./ui/Switch.tsx";

export function TextFileDialog({
  file,
  onClose,
  fallbackFocus,
}: {
  /** Null while closed; kept mounted, it can leave as it came. */
  file: TextFile | null;
  onClose: () => void;
  fallbackFocus?: () => void;
}) {
  return (
    <Modal
      open={file !== null}
      onClose={onClose}
      title={file?.attachment.filename ?? ""}
      reader
      fallbackFocus={fallbackFocus}
      footer={
        file ? (
          <DownloadLink
            href={attachmentDownloadUrl(file.attachment.id)}
            filename={file.attachment.filename}
            className={buttonClass()}
          />
        ) : null
      }
    >
      {file ? <TextFileView key={file.attachment.id} file={file} /> : null}
    </Modal>
  );
}

type View = "source" | "rendered";

function TextFileView({ file: { attachment, text } }: { file: TextFile }) {
  const t = useT(chat);
  const [view, setView] = useState<View>("source");
  const [wrap, setWrap] = useState(true);
  const lines = useMemo(() => textLines(text), [text]);
  return (
    <div className="lr-text-file">
      <div className="lr-text-file-tools">
        {attachment.content_type === "text/markdown" ? (
          <ChipGroup<View>
            label={t("textFile.view")}
            options={[
              { value: "source", label: t("textFile.source") },
              { value: "rendered", label: t("textFile.rendered") },
            ]}
            value={view}
            onChange={setView}
          />
        ) : null}
        {view === "source" ? (
          <Switch
            label={t("textFile.wrap")}
            checked={wrap}
            onChange={(event) => setWrap(event.currentTarget.checked)}
          />
        ) : null}
      </div>
      {/* Focusable, so that the arrow keys scroll it. */}
      <div
        className="lr-text-file-pane"
        role="group"
        aria-label={attachment.filename}
        tabIndex={0}
      >
        {view === "source" ? (
          <NumberedLines
            lines={lines}
            lang={fileLanguage(attachment.filename)}
            wrap={wrap}
          />
        ) : (
          <div className="lr-message-text">
            <MessageContent content={lines.join("\n")} />
          </div>
        )}
      </div>
    </div>
  );
}

function NumberedLines({
  lines,
  lang,
  wrap,
}: {
  lines: string[];
  lang: string;
  wrap: boolean;
}) {
  // Thousands of elements, the same ones while only `wrap` changes.
  const rows = useMemo(
    () =>
      tokenLines(codeTokens(lang, lines.join("\n"))).map((tokens, n) => (
        // The line break is there for copying; it draws nothing.
        <span key={n} className="lr-text-line">
          <CodeText tokens={tokens} />
          {"\n"}
        </span>
      )),
    [lines, lang],
  );
  return (
    <pre
      className={wrap ? "lr-text-lines is-wrapped" : "lr-text-lines"}
      style={{ "--lr-digits": String(lines.length).length } as CSSProperties}
    >
      <code>{rows}</code>
    </pre>
  );
}
