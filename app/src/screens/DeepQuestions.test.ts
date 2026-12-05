import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen, fireEvent, cleanup, waitFor } from '@testing-library/svelte';
import DeepQuestions from './DeepQuestions.svelte';
import { useBackend, type DeepQuestion, type DeepQuestions as Deep } from '../lib/api';
import { FakeBackend } from '../lib/api/fake';

function question(over: Partial<DeepQuestion>): DeepQuestion {
  return {
    key: 'water_main',
    section: 'emergency',
    kind: 'fact',
    group: 'shutoffs',
    label: 'Water main shutoff',
    question: 'Where is your water main shutoff?',
    example: 'Basement, front wall',
    sensitive: false,
    always_sealed: false,
    private_default: false,
    emergency: false,
    answered: false,
    fact: null,
    account: null,
    facts: [],
    notes: [],
    contacts: [],
    ...over,
  };
}

function data(qs: DeepQuestion[], can_edit = true): Deep {
  const emergency = qs.filter((q) => q.section === 'emergency');
  const quirks = qs.filter((q) => q.section === 'quirks');
  const sec = (key: string, title: string, questions: DeepQuestion[]) => ({
    key,
    title,
    intro: `${title} intro`,
    answered: questions.filter((q) => q.answered).length,
    total: questions.length,
    questions,
  });
  const sections = [sec('emergency', 'In an emergency', emergency), sec('quirks', 'Quirks only you know', quirks)];
  return {
    property_name: 'Home',
    can_edit,
    answered: qs.filter((q) => q.answered).length,
    total: qs.length,
    sections,
    rooms: [{ id: 'r1', name: 'Kitchen' }],
    things: [],
  };
}

const base = () => [
  question({}),
  question({ key: 'first_aid', label: 'First-aid kit', question: 'Where is the first-aid kit?' }),
  question({
    key: 'quirk_switch',
    section: 'quirks',
    kind: 'quirk',
    group: '',
    label: 'Surprising switch',
    question: 'Is there a light switch that controls something unexpected?',
  }),
];

describe('Get to know your home (D-369)', () => {
  beforeEach(() => {
    cleanup();
    try {
      localStorage.removeItem('hw-deep-skipped');
    } catch {
      /* no storage */
    }
  });

  it('lists topics with their progress', async () => {
    const qs = base();
    qs[0].answered = true;
    useBackend(new FakeBackend({ deep_questions: () => data(qs) }));
    render(DeepQuestions);
    expect(await screen.findByTestId('deep-total')).toBeTruthy();
    expect(screen.getByTestId('deep-total').textContent).toContain('1 of 3');
    expect(screen.getByTestId('deep-section-emergency').textContent).toContain('1 of 2');
    expect(screen.getByTestId('deep-section-quirks').getAttribute('href')).toBe('#/deep/quirks');
  });

  it('asks one question at a time, saves at once, and moves on', async () => {
    let qs = base();
    const fake = new FakeBackend({
      deep_questions: () => data(qs),
      deep_answer: (a: { key: string; value: string }) => {
        qs = qs.map((q) => (q.key === a.key ? { ...q, answered: true, fact: { value: a.value, sensitive: false } as never } : q));
        return data(qs);
      },
    });
    useBackend(fake);
    render(DeepQuestions, { section: 'emergency' });
    expect(await screen.findByRole('heading', { name: 'Where is your water main shutoff?' })).toBeTruthy();
    await fireEvent.input(screen.getByLabelText('Water main shutoff'), { target: { value: 'Basement' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('heading', { name: 'Where is the first-aid kit?' })).toBeTruthy();
    expect(fake.calls.find((c) => c.cmd === 'deep_answer')!.args).toEqual({ key: 'water_main', value: 'Basement' });
    expect(screen.getByRole('status').textContent).toContain('Saved');
  });

  it('Skip moves on without saving, and the end of a topic says so', async () => {
    const fake = new FakeBackend({ deep_questions: () => data(base()) });
    useBackend(fake);
    render(DeepQuestions, { section: 'emergency' });
    await screen.findByRole('heading', { name: 'Where is your water main shutoff?' });
    await fireEvent.click(screen.getByRole('button', { name: 'Skip' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Skip' }));
    expect(await screen.findByRole('heading', { name: 'In an emergency: done' })).toBeTruthy();
    expect(screen.getByText(/You skipped 2 questions/)).toBeTruthy();
    expect(fake.calls.some((c) => c.cmd === 'deep_answer')).toBe(false);
  });

  it('a quirk takes several answers and Private seals it', async () => {
    let qs = base();
    const fake = new FakeBackend({
      deep_questions: () => data(qs),
      deep_answer: (a: { key: string; value: string; sensitive?: boolean }) => {
        qs = qs.map((q) =>
          q.key === a.key
            ? { ...q, answered: true, notes: [...q.notes, { id: `n${q.notes.length}`, text: a.value, sensitive: !!a.sensitive, about: 'The house' }] }
            : q,
        );
        return data(qs);
      },
    });
    useBackend(fake);
    render(DeepQuestions, { section: 'quirks' });
    await screen.findByRole('heading', { name: /light switch/ });
    await fireEvent.input(screen.getByLabelText('Your answer'), { target: { value: 'Garage switch runs the basement' } });
    await fireEvent.click(screen.getByRole('checkbox'));
    await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(screen.getByText('Garage switch runs the basement')).toBeTruthy());
    expect(fake.calls.find((c) => c.cmd === 'deep_answer')!.args).toEqual({
      key: 'quirk_switch',
      value: 'Garage switch runs the basement',
      sensitive: true,
    });
    expect(screen.getByText('sealed volume')).toBeTruthy();
    // Still on the same question, ready for another.
    expect(screen.getByRole('button', { name: 'Add another' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Next' })).toBeTruthy();
  });

  it('a limited member sees answers but no form', async () => {
    const qs = base();
    qs[0] = { ...qs[0], answered: true, fact: { value: 'Basement', sensitive: false } as never };
    useBackend(new FakeBackend({ deep_questions: () => data(qs, false) }));
    render(DeepQuestions, { section: 'emergency' });
    // It opens on the first unanswered question; Back shows the answered one.
    await screen.findByRole('heading', { name: 'Where is the first-aid kit?' });
    await fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect(await screen.findByText(/Recorded: Basement/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();
  });

  it('a secret shows Private ticked and fixed, and never sends sensitive:false', async () => {
    const qs = [
      question({
        key: 'alarm_code',
        label: 'Alarm code',
        question: 'If there is a house alarm, what turns it off?',
        sensitive: true,
        always_sealed: true,
        private_default: true,
      }),
    ];
    const fake = new FakeBackend({ deep_questions: () => data(qs), deep_answer: () => data(qs) });
    useBackend(fake);
    render(DeepQuestions, { section: 'emergency' });
    await screen.findByRole('heading', { name: /house alarm/ });
    const box = screen.getByRole('checkbox', { name: 'Always kept in the sealed volume' }) as HTMLInputElement;
    expect(box.checked).toBe(true);
    expect(box.disabled).toBe(true);
    await fireEvent.input(screen.getByLabelText('Alarm code'), { target: { value: '4417' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(fake.calls.some((c) => c.cmd === 'deep_answer')).toBe(true));
    expect(fake.calls.find((c) => c.cmd === 'deep_answer')!.args).toEqual({ key: 'alarm_code', value: '4417' });
  });

  it('Private starts as the core will apply it (Wi-Fi starts ticked)', async () => {
    const qs = [
      question({
        key: 'wifi',
        label: 'Wi-Fi network and password',
        question: 'What is the Wi-Fi network and password?',
        private_default: true,
      }),
    ];
    useBackend(new FakeBackend({ deep_questions: () => data(qs) }));
    render(DeepQuestions, { section: 'emergency' });
    await screen.findByRole('heading', { name: /Wi-Fi/ });
    expect((screen.getByRole('checkbox') as HTMLInputElement).checked).toBe(true);
  });
});
