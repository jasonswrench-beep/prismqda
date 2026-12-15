import { useState } from 'react';
import { Button, Checkbox, CheckboxGroup, Dialog, Heading, Input, Label, Modal, ModalOverlay, TextField } from 'react-aria-components';
import { call, toApiError } from '../bridge';
import { refreshCases } from '../state/actions';
import { announce } from '../state/announce';
import { appStore, useApp } from '../state/app';
import { Notice } from './common';
import { t, tn } from '../i18n';

/**
 * New Case: a case is a person, site, or group that documents belong to, so they can be compared and filtered together.
 * Name it and choose the documents it holds now (the open document is already chosen); documents can be added later (EditCaseDialog).
 */
export function NewCaseDialog() {
  const sources = useApp((s) => s.sources);
  const openId = useApp((s) => s.currentSourceId);
  const cases = useApp((s) => s.cases);
  const [name, setName] = useState('');
  const [chosen, setChosen] = useState<string[]>(openId === null ? [] : [String(openId)]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const close = () => appStore.set({ dialog: null });

  const submit = async () => {
    setError(null);
    const trimmed = name.trim();
    if (!trimmed) return setError(t('Give the case a name.'));
    if (cases.some((c) => c.name.toLowerCase() === trimmed.toLowerCase())) return setError(t('There is already a case named {trimmed}.', { trimmed }));
    setBusy(true);
    try {
      const made = await call('case.add', { name: trimmed });
      for (const id of chosen) await call('case.assign', { case_id: made.id, source_id: Number(id) });
      await refreshCases();
      announce(chosen.length > 0 ? tn(chosen.length, { one: 'Added the case {trimmed} with {count} document.', other: 'Added the case {trimmed} with {count} documents.' }, { trimmed }) : t('Added the case {trimmed}.', { trimmed }));
      close();
    } catch (e) {
      setError(toApiError(e).message);
      setBusy(false);
    }
  };

  return (
    <ModalOverlay isOpen isDismissable={false} onOpenChange={(open) => !open && close()} className="overlay">
      <Modal className="modal">
        <Dialog className="dialog" aria-labelledby="new-case-title">
          <Heading slot="title" id="new-case-title" className="dialog-title">{t('New case')}</Heading>
          {error ? <Notice>{error}</Notice> : null}
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void submit();
            }}
            noValidate
          >
            <TextField value={name} onChange={setName} className="field" autoFocus>
              <Label>{t('Name')}</Label>
              <Input />
            </TextField>
            {sources.length > 0 ? (
              <CaseDocuments chosen={chosen} onChange={setChosen} />
            ) : (
              <p className="help">{t('There are no documents yet. The case can hold documents once they are added.')}</p>
            )}
            <div className="actions">
              <Button type="submit" className="primary" isDisabled={busy}>{t('Add case')}</Button>
              <Button type="button" onPress={close}>{t('Cancel')}</Button>
            </div>
          </form>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

function CaseDocuments(props: { chosen: string[]; onChange: (v: string[]) => void }) {
  const sources = useApp((s) => s.sources);
  return (
    <CheckboxGroup value={props.chosen} onChange={props.onChange} className="field case-docs">
      <Label>{t('Documents in this case')}</Label>
      {sources.map((s) => (
        <Checkbox key={s.id} value={String(s.id)} className="check">
          <div className="box" aria-hidden="true">
            <svg viewBox="0 0 18 18" width="14" height="14" focusable="false">
              <polyline points="1 9 7 14 15 4" fill="none" stroke="currentColor" strokeWidth="2.4" />
            </svg>
          </div>
          {s.name}
        </Checkbox>
      ))}
    </CheckboxGroup>
  );
}

/**
 * Edit case: give the case another name, change which documents belong to it, or delete it. Deleting a case leaves its documents and
 * their codings alone. Each change is one step of Undo.
 */
export function EditCaseDialog({ caseId }: { caseId: number }) {
  const row = useApp((s) => s.cases.find((c) => c.id === caseId) ?? null);
  const [name, setName] = useState(row?.name ?? '');
  const [chosen, setChosen] = useState<string[]>((row?.source_ids ?? []).map(String));
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const close = () => appStore.set({ dialog: null });
  const finish = async (said: string) => {
    await refreshCases();
    appStore.set((s) => ({ dialog: null, dataVersion: s.dataVersion + 1 }));
    announce(said);
  };

  const save = async () => {
    if (!row) return;
    setError(null);
    const trimmed = name.trim();
    if (!trimmed) return setError(t('Give the case a name.'));
    setBusy(true);
    try {
      if (trimmed !== row.name) await call('case.rename', { id: caseId, name: trimmed });
      const before = new Set((row.source_ids ?? []).map(String));
      const after = new Set(chosen);
      for (const id of chosen) if (!before.has(id)) await call('case.assign', { case_id: caseId, source_id: Number(id) });
      for (const id of before) if (!after.has(id)) await call('case.unassign', { case_id: caseId, source_id: Number(id) });
      await finish(t('Saved the case {trimmed}.', { trimmed }));
    } catch (e) {
      setError(toApiError(e).message);
      setBusy(false);
      // Some of the changes may have been made before the one that failed, so the case is read again.
      await refreshCases();
    }
  };

  const remove = async () => {
    if (!row) return;
    setBusy(true);
    try {
      await call('case.delete', { id: caseId });
      await finish(t('Deleted the case {name}. Its documents are still here.', { name: row.name }));
    } catch (e) {
      setError(toApiError(e).message);
      setBusy(false);
    }
  };

  if (!row) return null;
  return (
    <ModalOverlay isOpen isDismissable={false} onOpenChange={(open) => !open && close()} className="overlay">
      <Modal className="modal">
        <Dialog className="dialog" aria-labelledby="edit-case-title">
          <Heading slot="title" id="edit-case-title" className="dialog-title">{t('Edit case')}</Heading>
          {error ? <Notice>{error}</Notice> : null}
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void save();
            }}
            noValidate
          >
            <TextField value={name} onChange={setName} className="field" autoFocus>
              <Label>{t('Name')}</Label>
              <Input />
            </TextField>
            <CaseDocuments chosen={chosen} onChange={setChosen} />
            {row.units > 0 ? (
              <p className="help">{tn(row.units, { one: 'The case also holds {count} unit of a document on its own (a survey answer, a post). That stays as it is.', other: 'The case also holds {count} units of documents on their own (survey answers, posts). Those stay as they are.' })}</p>
            ) : null}
            {confirming ? (
              <Notice kind="warning">{t('Delete the case {name}? Its values for the variables of cases go with it. Its documents and their codings stay. Undo puts the case back.', { name: row.name })}</Notice>
            ) : null}
            <div className="actions">
              <Button type="submit" className="primary" isDisabled={busy}>{t('Save changes')}</Button>
              <Button type="button" onPress={close}>{t('Cancel')}</Button>
              {confirming ? (
                <Button type="button" className="danger" onPress={() => void remove()} isDisabled={busy}>{t('Yes, delete this case')}</Button>
              ) : (
                <Button type="button" onPress={() => setConfirming(true)} isDisabled={busy}>{t('Delete this case…')}</Button>
              )}
            </div>
          </form>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
