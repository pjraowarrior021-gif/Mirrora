import * as React from "react";
import { KeyRound, LockKeyhole, Unlock } from "lucide-react";
import { api, errorText } from "@/lib/api";
import { useAppStore } from "@/store/app";
import { Logo } from "@/components/Logo";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/primitives";

export function PrivacyOverlay() {
  const privacy = useAppStore((s) => s.privacy);
  const setPrivacy = useAppStore((s) => s.setPrivacy);
  const pushToast = useAppStore((s) => s.pushToast);
  const [pin, setPin] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);
  const [now, setNow] = React.useState(() => Date.now());
  const inputRef = React.useRef<HTMLInputElement>(null);

  React.useEffect(() => {
    if (!privacy.locked) {
      setPin("");
      setError(null);
      return;
    }
    const t = window.setTimeout(() => inputRef.current?.focus(), 80);
    return () => window.clearTimeout(t);
  }, [privacy.locked]);

  const lockoutUntil = privacy.lockoutUntil ?? 0;
  const lockedOut = lockoutUntil > now;

  React.useEffect(() => {
    if (!privacy.locked || !lockedOut) return;
    const t = window.setInterval(() => setNow(Date.now()), 500);
    return () => window.clearInterval(t);
  }, [privacy.locked, lockedOut]);

  if (!privacy.locked) return null;

  const remaining = Math.max(0, Math.ceil((lockoutUntil - now) / 1000));

  const unlock = async (e?: React.FormEvent) => {
    e?.preventDefault();
    if (busy) return;
    if (privacy.pinSet && lockedOut) return;
    setBusy(true);
    setError(null);
    try {
      const next = await api.privacyUnlock(privacy.pinSet ? pin : null);
      setPrivacy(next);
      setPin("");
      pushToast({ kind: "success", title: "Welcome back", message: "MIRRORA is unlocked. Permissions and sessions were not re-granted automatically." });
    } catch (err) {
      setError(errorText(err));
      setPin("");
      inputRef.current?.focus();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="privacy-lock-title"
      className="fixed inset-0 z-[100] flex flex-col items-center justify-center overflow-y-auto bg-[#05060b] px-6 py-10 text-fg animate-fade-in"
    >
      <div aria-hidden="true" className="bg-ambient pointer-events-none absolute inset-0 opacity-90" />
      <div aria-hidden="true" className="bg-grid pointer-events-none absolute inset-0 opacity-60 [mask-image:radial-gradient(ellipse_at_center,black,transparent_75%)]" />

      <div className="relative w-full max-w-md">
        <div className="mb-8 flex items-center justify-center gap-2.5">
          <Logo size={26} />
          <span className="text-sm font-extrabold tracking-[0.22em] text-fg">MIRRORA</span>
        </div>

        <div className="orbit-border panel relative overflow-hidden rounded-panel px-7 pb-7 pt-9 text-center shadow-pop">
          <div className="mx-auto mb-5 grid size-16 place-items-center rounded-full border border-danger/30 bg-danger-soft text-danger shadow-[0_0_40px_-8px_var(--danger)]">
            <LockKeyhole className="size-7" />
          </div>
          <h1 id="privacy-lock-title" className="text-[22px] font-extrabold tracking-[-0.02em] text-fg">
            MIRRORA is locked
          </h1>
          <p className="mx-auto mt-2 max-w-sm text-[13px] leading-relaxed text-fg-muted">
            Mirror sessions were stopped, transfers paused, the Link listener stopped and clipboard sync disabled.
            Remote control stays blocked until you unlock.
          </p>

          <form onSubmit={unlock} className="mt-6 flex flex-col gap-3 text-left">
            {privacy.pinSet ? (
              <>
                <label htmlFor="privacy-pin" className="text-xs font-semibold text-fg-muted">
                  Enter your PIN to unlock
                </label>
                <Input
                  id="privacy-pin"
                  ref={inputRef}
                  type="password"
                  inputMode="numeric"
                  autoComplete="off"
                  maxLength={12}
                  value={pin}
                  disabled={lockedOut || busy}
                  onChange={(e) => setPin(e.target.value.replace(/\D/g, ""))}
                  placeholder="4–12 digits"
                  className="h-11 text-center font-mono text-lg tracking-[0.5em]"
                  aria-invalid={!!error}
                />
              </>
            ) : (
              <p className="rounded-xl border border-line bg-surface-2/60 px-3.5 py-2.5 text-xs leading-relaxed text-fg-muted">
                No PIN is set, so anyone using this Windows account can unlock. Add a PIN in Security Center for
                stronger protection.
              </p>
            )}

            {lockedOut ? (
              <p role="alert" className="text-center text-xs font-semibold text-warning">
                Too many attempts. Try again in {remaining}s.
              </p>
            ) : error ? (
              <p role="alert" className="text-center text-xs font-semibold text-danger">
                {error}
              </p>
            ) : null}

            <Button
              type="submit"
              variant="primary"
              size="lg"
              loading={busy}
              disabled={privacy.pinSet ? lockedOut || pin.length < 4 : false}
              className="mt-1 w-full"
            >
              {!busy ? privacy.pinSet ? <Unlock className="size-4" /> : <KeyRound className="size-4" /> : null}
              {privacy.pinSet ? "Unlock MIRRORA" : "Unlock"}
            </Button>
          </form>

          {privacy.failedAttempts > 0 && !lockedOut ? (
            <p className="mt-4 text-[11.5px] text-fg-subtle">
              {privacy.failedAttempts} failed {privacy.failedAttempts === 1 ? "attempt" : "attempts"} since the last
              unlock. Five failures trigger a short lockout.
            </p>
          ) : null}
        </div>

        <p className="mt-5 text-center text-[11.5px] leading-relaxed text-fg-subtle">
          Emergency Privacy Lock is always available from the title bar, the tray menu and <kbd className="font-mono">Ctrl+Shift+L</kbd>.
        </p>
      </div>
    </div>
  );
}
