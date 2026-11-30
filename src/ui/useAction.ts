import { useCallback, useState } from "react";

/**
 * Runs actions that can fail: whether one is running, and the last one's
 * reason to show. Each new action clears the reason, and a failure sets it.
 * `then` gets what an action that succeeds resolves to; the promise `run`
 * returns settles once the action has, and never rejects.
 */
export function useAction() {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const run = useCallback(
    <T>(action: Promise<T>, then?: (value: T) => void): Promise<void> => {
      setBusy(true);
      setProblem(null);
      return action
        .then(then, (error: Error) => setProblem(error.message))
        .finally(() => setBusy(false));
    },
    [],
  );
  return { busy, problem, setProblem, run };
}
