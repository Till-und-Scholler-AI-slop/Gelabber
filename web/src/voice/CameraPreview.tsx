// The own camera before anyone else sees it (GEL-170): the question the
// camera button asks, and the picture both it and Settings › Video show.

import { useEffect, useRef, useState } from "react";

import { Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Checkbox } from "../components/ui/Checkbox.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { voiceSettings } from "../i18n/catalogs/voiceSettings.ts";
import { useBackgroundProblem } from "./background.ts";
import { useCameraPreview, type CameraPreview } from "./cameraPreview.ts";
import { closeCameraPreview, turnCameraOn, useVoice } from "./session.ts";
import { useMediaSettings } from "./settings.ts";
import "./quality.css";

/** The picture as the own tile shows it: mirrored, uncropped. */
export function CameraPicture({ preview }: { preview: CameraPreview }) {
  const t = useT(texts);
  const video = useRef<HTMLVideoElement>(null);
  const stream = preview.phase === "live" ? preview.stream : null;
  useEffect(() => {
    if (video.current) video.current.srcObject = stream;
  }, [stream]);
  return (
    <div className="camera-preview">
      <div className="camera-preview-picture">
        {stream ? (
          <video
            ref={video}
            autoPlay
            playsInline
            muted
            aria-label={t("cameraPreview.picture")}
          />
        ) : null}
        <p role={preview.phase === "failed" ? "alert" : "status"}>
          {preview.phase === "starting" ? t("cameraPreview.starting") : null}
          {preview.phase === "failed" ? preview.error : null}
        </p>
      </div>
      {preview.phase === "live" && preview.note ? (
        <p role="status" className="media-hint">
          {preview.note}
        </p>
      ) : null}
    </div>
  );
}

/** Where the question shows: once in the shell, whichever control asked. */
export function CameraPreviewHost() {
  const open = useVoice((s) => s.cameraPreview);
  return open ? <CameraPreviewDialog /> : null;
}

/** Settings › Ton & Video: the camera as it is chosen there. */
export function CameraTest({ onClose }: { onClose: () => void }) {
  const t = useT(voiceSettings);
  const tc = useT(common);
  const { preview, retry } = useCameraPreview(true);
  return (
    <Modal
      open
      onClose={onClose}
      title={t("camera.test")}
      footer={
        <>
          {preview.phase === "failed" ? (
            <Button onClick={retry}>{tc("tryAgain")}</Button>
          ) : null}
          <Button variant="primary" onClick={onClose}>
            {tc("close")}
          </Button>
        </>
      }
    >
      <CameraPicture preview={preview} />
    </Modal>
  );
}

function CameraPreviewDialog() {
  const t = useT(texts);
  const tc = useT(common);
  const { preview, retry, take } = useCameraPreview(true);
  const [dontAsk, setDontAsk] = useState(false);
  const patch = useMediaSettings((s) => s.patch);
  const background = useMediaSettings((s) => s.cameraBackground);
  const backgroundFailed = useBackgroundProblem((s) => s.effect === background);
  return (
    <Modal
      open
      onClose={closeCameraPreview}
      title={t("cameraPreview.title")}
      footer={
        <>
          <Button variant="ghost" onClick={closeCameraPreview}>
            {tc("cancel")}
          </Button>
          {preview.phase === "failed" ? (
            <Button variant="primary" onClick={retry}>
              {tc("tryAgain")}
            </Button>
          ) : (
            <Button
              variant="primary"
              disabled={preview.phase !== "live"}
              onClick={() => {
                const stream = take();
                if (!stream) return;
                if (dontAsk) patch({ cameraPreview: false });
                turnCameraOn(stream);
              }}
            >
              {t("controls.cameraOn")}
            </Button>
          )}
        </>
      }
    >
      <CameraPicture preview={preview} />
      {preview.phase === "failed" && backgroundFailed ? (
        <Button
          size="sm"
          className="self-start"
          onClick={() => patch({ cameraBackground: "off" })}
        >
          {t("cameraPreview.noBackground")}
        </Button>
      ) : null}
      <p className="media-hint">{t("cameraPreview.hint")}</p>
      <Checkbox
        label={t("cameraPreview.dontAsk")}
        checked={dontAsk}
        onChange={(event) => setDontAsk(event.target.checked)}
      />
    </Modal>
  );
}
