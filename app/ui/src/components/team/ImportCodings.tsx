// Who has coded, beyond the people at this computer: an AI model added as a coder, and codings made elsewhere brought in from a spreadsheet.

import { useEffect, useState, type FormEvent } from 'react';
import { Button, Dialog, Heading, Modal, ModalOverlay } from 'react-aria-components';
import { call, toApiError } from '../../bridge';
import { cleanTypedPath } from '../../pickFile';
import { refreshCoders, refreshEverything } from '../../state/actions';
import { announce } from '../../state/announce';
import type { CodingImportReport } from '../../types';
import { FileChooser, useInspect } from '../DataTools';
import { Notice } from '../common';
import { Tick } from '../Tick';
import { list, t, tn } from '../../i18n';

/** Adds an AI model as a coder, so its codings are reported as a model's and never as a person's. */
export function AddModelDialog(props: { onClose: () => void }) {
  const [name, setName] = useState('');
  const [model, setModel] = useState('');
  const [version, setVersion] = useState('');
  const [provider, setProvider] = useState('');
  const [error, setError] = useState<string | null>(null);

  const add = async () => {
    setError(null);
    if (name.trim() === '' || model.trim() === '') return setError(t('Give the coder a name, and say which model it is.'));
    try {
      await call('coder.add', { name: name.trim(), role: 'model', model_name: model.trim(), model_version: version.trim() || null, provider: provider.trim() || null });
      await refreshCoders();
      announce(t('Added {name} as a coder that is an AI model.', { name: name.trim() }));
      props.onClose();
    } catch (e) {
      setError(toApiError(e).message);
    }
  };
  const box = (id: string, label: string, value: string, set: (v: string) => void, help?: string) => (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <input id={id} type="text" value={value} onChange={(e) => set(e.target.value)} autoComplete="off" aria-describedby={help ? `${id}-help` : undefined} data-testid={id} />
      {help ? <p id={`${id}-help`} className="help">{help}</p> : null}
    </div>
  );
  return (
    <ModalOverlay isOpen isDismissable onOpenChange={(open) => !open && props.onClose()} className="overlay">
      <Modal className="modal">
        <Dialog className="dialog" aria-labelledby="add-model-title">
          <Heading slot="title" id="add-model-title" className="dialog-title">{t('Add an AI model as a coder')}</Heading>
          <p className="help">{t('Agreement with a model is reported as concordance, and the model is named in the methods section. Nothing is sent to the model: this only says whose codings are whose.')}</p>
          {error ? <Notice>{error}</Notice> : null}
          <form
            onSubmit={(e: FormEvent) => {
              e.preventDefault();
              void add();
            }}
            noValidate
          >
            {box('model-coder-name', t('Name of the coder'), name, setName, t('The name the lists and the reports use.'))}
            {box('model-coder-model', t('Which model'), model, setModel)}
            {box('model-coder-version', t('Version (if you know it)'), version, setVersion)}
            {box('model-coder-provider', t('Who makes it (if you want it named)'), provider, setProvider)}
            <div className="actions">
              <Button type="submit" className="primary" data-testid="model-coder-add">{t('Add the coder')}</Button>
              <Button type="button" onPress={props.onClose}>{t('Cancel')}</Button>
            </div>
          </form>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

/** The column whose name says most plainly what it is for, or none. */
export function guessColumn(names: string[], words: string[]): string {
  const parts = (n: string) => n.toLowerCase().split(/[^\p{L}\p{N}]+/u);
  for (const w of words) {
    const exact = names.find((n) => n.trim().toLowerCase() === w);
    if (exact) return exact;
  }
  return names.find((n) => parts(n).some((p) => words.includes(p))) ?? '';
}

interface CoderChoice {
  model: boolean;
  modelName: string;
}

/** Brings in codings made elsewhere: a spreadsheet with a row for each coding, naming the unit, the code, and who coded it. */
export function ImportCodingsDialog(props: { onClose: () => void }) {
  const file = useInspect();
  const [unit, setUnit] = useState('');
  const [code, setCode] = useState('');
  const [coder, setCoder] = useState('');
  const [one, setOne] = useState('');
  const [note, setNote] = useState('');
  const [confidence, setConfidence] = useState('');
  const [names, setNames] = useState<string[]>([]);
  const [choices, setChoices] = useState<Record<string, CoderChoice>>({});
  const [result, setResult] = useState<CodingImportReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const columns = (file.read?.columns ?? []).map((c) => c.name);
  useEffect(() => {
    if (!file.read) return;
    const all = file.read.columns.map((c) => c.name);
    setUnit(guessColumn(all, ['unit_id', 'unit', 'response_id', 'id']));
    setCode(guessColumn(all, ['code', 'theme', 'category', 'label']));
    setCoder(guessColumn(all, ['coder', 'rater', 'coded_by', 'annotator']));
    setNote(guessColumn(all, ['rationale', 'note', 'notes', 'comment']));
    setConfidence(guessColumn(all, ['confidence', 'certainty']));
    setResult(null);
  }, [file.read]);

  // Who coded: the names in the column chosen, or the one name typed.
  const readPath = file.read ? cleanTypedPath(file.path) : '';
  useEffect(() => {
    setError(null);
    if (readPath === '' || coder === '') return setNames([]);
    let live = true;
    call('codings.coders', { path: readPath, column: coder })
      .then((r) => live && setNames(r))
      .catch((e) => {
        if (!live) return;
        setNames([]);
        setError(toApiError(e).message);
      });
    return () => {
      live = false;
    };
  }, [file.read, coder]); // eslint-disable-line react-hooks/exhaustive-deps

  const who = coder === '' ? (one.trim() === '' ? [] : [one.trim()]) : names;
  const choice = (n: string): CoderChoice => choices[n] ?? { model: false, modelName: '' };
  const unnamed = who.filter((n) => choice(n).model && choice(n).modelName.trim() === '');
  const why =
    unit === ''
      ? t('Choose the column that names the unit.')
      : code === ''
        ? t('Choose the column that holds the code.')
        : who.length === 0
          ? t('Choose the column that says who coded, or type one name.')
          : unnamed.length > 0
            ? t('Say which model {names} is.', { names: list(unnamed) })
            : null;

  const bring = async () => {
    setBusy(true);
    setError(null);
    try {
      const coders = Object.fromEntries(who.filter((n) => choice(n).model).map((n) => [n, { model: true, model_name: choice(n).modelName.trim() }]));
      const done = await call('codings.import', {
        path: readPath,
        unit_id_column: unit,
        code_column: code,
        coder_column: coder === '' ? null : coder,
        default_coder: coder === '' ? one.trim() : null,
        rationale_column: note === '' ? null : note,
        confidence_column: confidence === '' ? null : confidence,
        coders,
      });
      setResult(done);
      await refreshEverything();
      announce(tn(done.codings, { one: 'Brought in {count} coding.', other: 'Brought in {count} codings.' }));
    } catch (e) {
      setError(toApiError(e).message);
    } finally {
      setBusy(false);
    }
  };

  const pick = (id: string, label: string, value: string, set: (v: string) => void, none: string) => (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <select
        id={id}
        value={value}
        onChange={(e) => {
          set(e.target.value);
          setResult(null);
        }}
        data-testid={id}
      >
        <option value="">{none}</option>
        {columns.map((c) => (
          <option key={c} value={c}>{c}</option>
        ))}
      </select>
    </div>
  );

  return (
    <ModalOverlay isOpen isDismissable={false} onOpenChange={(open) => !open && props.onClose()} className="overlay">
      <Modal className="modal modal-wide">
        <Dialog className="dialog ve-transform" aria-labelledby="codings-title">
          <Heading slot="title" id="codings-title" className="dialog-title">{t('Import codings from a spreadsheet')}</Heading>
          <p className="help">{t('A row for each coding: which unit, which code, and who coded it. The unit is known by the identifier it had when its text was imported (the unit ID column), so import the text first. A code that is not in the codebook is made.')}</p>
          {error ? <Notice>{error}</Notice> : null}
          {file.error ? <Notice>{file.error}</Notice> : null}
          <FileChooser id="codings-file" label={t('Full path of the file')} path={file.path} setPath={file.setPath} onRead={() => void file.inspect()} busy={file.busy} read={file.read} />
          {file.read ? (
            <form
              onSubmit={(e: FormEvent) => {
                e.preventDefault();
                if (why === null && !busy && result === null) void bring();
              }}
              noValidate
            >
              {pick('codings-unit', t('The column that names the unit'), unit, setUnit, t('Choose a column'))}
              {pick('codings-code', t('The column that holds the code'), code, setCode, t('Choose a column'))}
              {pick('codings-coder', t('The column that says who coded'), coder, setCoder, t('No such column: one coder made them all'))}
              {coder === '' ? (
                <div className="field">
                  <label htmlFor="codings-one">{t('Who made these codings')}</label>
                  <input id="codings-one" type="text" value={one} onChange={(e) => setOne(e.target.value)} autoComplete="off" data-testid="codings-one" />
                </div>
              ) : null}
              {pick('codings-note', t('The column of notes or reasons'), note, setNote, t('None'))}
              {pick('codings-confidence', t('The column of confidence'), confidence, setConfidence, t('None'))}
              {who.length > 0 ? (
                <fieldset className="stats-fieldset" data-testid="codings-who">
                  <legend>{t('Which of the coders are AI models')}</legend>
                  {who.map((n) => (
                    <div key={n}>
                      <Tick isSelected={choice(n).model} onChange={(model) => setChoices({ ...choices, [n]: { ...choice(n), model } })} testId={`codings-model-${n}`}>
                        {t('{name} is an AI model', { name: n })}
                      </Tick>
                      {choice(n).model ? (
                        <div className="field">
                          <label htmlFor={`codings-model-name-${n}`}>{t('Which model {name} is', { name: n })}</label>
                          <input id={`codings-model-name-${n}`} type="text" value={choice(n).modelName} onChange={(e) => setChoices({ ...choices, [n]: { model: true, modelName: e.target.value } })} autoComplete="off" />
                        </div>
                      ) : null}
                    </div>
                  ))}
                </fieldset>
              ) : null}
              {why ? <p className="muted" data-testid="codings-why">{why}</p> : null}
              <div className="actions">
                <Button type="submit" className="primary" isDisabled={why !== null || busy || result !== null} data-testid="codings-go">{busy ? t('Importing…') : t('Import the codings')}</Button>
                <Button type="button" onPress={props.onClose} data-testid="codings-close">{t('Close')}</Button>
              </div>
            </form>
          ) : (
            <div className="actions">
              <Button onPress={props.onClose}>{t('Close')}</Button>
            </div>
          )}
          {result ? (
            <ul data-testid="codings-result" role="status">
              <li>{tn(result.codings, { one: '{count} coding was brought in.', other: '{count} codings were brought in.' })}</li>
              {result.codes_created > 0 ? <li>{tn(result.codes_created, { one: '{count} code was made.', other: '{count} codes were made.' })}</li> : null}
              {result.coders_created > 0 ? <li>{tn(result.coders_created, { one: '{count} coder was added.', other: '{count} coders were added.' })}</li> : null}
              {result.unmatched_rows > 0 ? <li>{tn(result.unmatched_rows, { one: '{count} row names a unit that is not in the project: {names}.', other: '{count} rows name units that are not in the project, such as {names}.' }, { names: result.unmatched_examples.join(', ') })}</li> : null}
              {result.excluded_unit_rows > 0 ? <li>{tn(result.excluded_unit_rows, { one: '{count} row is for a unit that is left out of coding.', other: '{count} rows are for units that are left out of coding.' })}</li> : null}
              {result.empty_rows > 0 ? <li>{tn(result.empty_rows, { one: '{count} row has no unit, code, or coder.', other: '{count} rows have no unit, code, or coder.' })}</li> : null}
            </ul>
          ) : null}
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}
