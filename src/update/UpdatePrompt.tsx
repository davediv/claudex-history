import { useRef, useState } from "react";

import { type Backend, useBackend, useCoreEvent, useFollowed } from "../bridge";
import type { Progress } from "../bridge/generated/Progress";
import type { UpdateOffer } from "../bridge/generated/UpdateOffer";
import { ariaKeys } from "../shortcuts/registry";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { NoticeBanner, Problem, ProgressIndicator } from "../ui/Feedback";
import { fractionDone } from "../ui/progress";
import { useAction } from "../ui/useAction";
import "./update.css";

const askOffer = (backend: Backend) => backend.updateOffer();

/** The job the core names a download's progress by. */
const DOWNLOAD_JOB = "update";

/**
 * Offers the newer version a check found, at launch, once a day or from
 * Check now (US-43, D-66), until it is installed or put off with Later.
 */
export function UpdatePrompt() {
  const [offer, setOffer] = useFollowed("updateOffer", askOffer);
  // Each offer starts afresh, a failed install before it forgotten.
  return (
    offer && (
      <OfferDialog
        key={offer.version}
        offer={offer}
        onLater={() => setOffer(null)}
      />
    )
  );
}

/**
 * The offer: the newer version and its notes. Install downloads it,
 * verifies its signature against the app's updater key, installs it and
 * relaunches; Later, or the registry's `close` shortcut, puts it off until
 * the next check. A download that is refused, or an install that fails, is
 * said here, and the person can try again or put it off. While the update
 * is under way, both buttons wait, keeping the focus.
 */
function OfferDialog({
  offer,
  onLater,
}: {
  offer: UpdateOffer;
  onLater: () => void;
}) {
  const backend = useBackend();
  const install = useAction();
  const [installed, setInstalled] = useState(false);
  const [progress, setProgress] = useState<Progress | null>(null);
  const installButton = useRef<HTMLButtonElement>(null);
  useCoreEvent("progress", (next) => {
    if (next.job === DOWNLOAD_JOB) setProgress(next);
  });
  // Once Install is pressed, the update is under way.
  const waiting = install.busy || installed;

  function later() {
    if (waiting) return;
    onLater();
    void backend.dismissUpdate().catch(() => undefined);
  }

  function start() {
    setProgress(null);
    void install.run(backend.installUpdate(), () => setInstalled(true));
  }

  return (
    <Dialog
      title={`Claudex History ${offer.version} is available`}
      className="update"
      onClose={later}
      busy={waiting}
      initialFocus={installButton}
      notices={
        <>
          {install.busy && (
            <ProgressIndicator
              label="Downloading the update"
              value={fractionDone(progress)}
            />
          )}
          {installed && (
            <NoticeBanner tone="success">
              Installed. Claudex History is relaunching.
            </NoticeBanner>
          )}
          <Problem
            title="The update was not installed"
            problem={install.problem}
          />
        </>
      }
      actions={
        <>
          <Button
            aria-keyshortcuts={ariaKeys("close")}
            busy={waiting}
            onClick={later}
          >
            Later
          </Button>
          <Button
            ref={installButton}
            variant="primary"
            busy={waiting}
            onClick={start}
          >
            {install.busy ? "Installing…" : "Install"}
          </Button>
        </>
      }
    >
      <p>
        You have version {offer.currentVersion}. Install downloads the new
        version, checks its signature, installs it and relaunches the app.
      </p>
      {offer.notes ? (
        <div
          className="update__notes"
          role="region"
          aria-label="Release notes"
          tabIndex={0}
        >
          {offer.notes}
        </div>
      ) : (
        <p>This release has no notes.</p>
      )}
    </Dialog>
  );
}
