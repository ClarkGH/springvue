// One script, one scenario per run: SCENARIO picks the iteration, --vus and --duration set the load.
// Each endpoint gets its own metrics (latency_<name>, reqs_<name>, failed_<name>); requests that only
// prepare or clean up (the "prep" calls) are left out, so they never count toward an endpoint's numbers.
import exec from 'k6/execution';
import http from 'k6/http';
import { Counter, Rate, Trend } from 'k6/metrics';

const BASE_URL = __ENV.BASE_URL || 'http://127.0.0.1:8080';
const SCENARIO = __ENV.SCENARIO || 'list';
const USERS = Number(__ENV.USERS || 200);
const VUS = Number(__ENV.VUS || USERS);
const PASSWORD = 'bench-password';
const UPDATE_IDS_PER_USER = 10;
const JSON_HEADERS = { 'Content-Type': 'application/json' };

const ENDPOINTS = ['login', 'list', 'create', 'update', 'delete'];
const metrics = Object.fromEntries(ENDPOINTS.map((name) => [name, {
    latency: new Trend(`latency_${name}`, true),
    reqs: new Counter(`reqs_${name}`),
    failed: new Rate(`failed_${name}`),
}]));

export const options = {
    setupTimeout: '120s',
    // k6's own totals would mix in the prep calls; the per-endpoint metrics above are the results.
    summaryTrendStats: ['avg', 'min', 'med', 'p(95)', 'p(99)', 'max'],
};

function username(index) {
    return `bench-${String(index + 1).padStart(4, '0')}`;
}

// VU ids start at 1. More VUs than users would share users; the run script keeps VUS <= USERS.
function userIndex() {
    return (exec.vu.idInTest - 1) % USERS;
}

function record(name, response, expectedStatus) {
    const m = metrics[name];
    m.latency.add(response.timings.duration);
    m.reqs.add(1);
    m.failed.add(response.status !== expectedStatus);
    return response;
}

function auth(token) {
    return { headers: { ...JSON_HEADERS, Authorization: `Bearer ${token}` } };
}

function loginBody(index) {
    return JSON.stringify({ username: username(index), password: PASSWORD });
}

// Tokens and todo ids are fetched before the timed part. Logins run in parallel to keep setup short.
export function setup() {
    if (SCENARIO === 'login') {
        return {};
    }
    const count = Math.min(VUS, USERS);
    const logins = http.batch(Array.from({ length: count }, (_, i) =>
        ['POST', `${BASE_URL}/api/auth/login`, loginBody(i), { headers: JSON_HEADERS }]));
    const tokens = logins.map((r, i) => {
        if (r.status !== 200) {
            throw new Error(`setup login for ${username(i)} got ${r.status}; was the database reseeded?`);
        }
        return r.json('token');
    });
    const lists = http.batch(tokens.map((t) => ['GET', `${BASE_URL}/api/todos`, null, auth(t)]));
    const todoIds = lists.map((r) => r.json().slice(0, UPDATE_IDS_PER_USER).map((todo) => todo.id));
    return { tokens, todoIds };
}

function login() {
    const body = loginBody(userIndex());
    record('login', http.post(`${BASE_URL}/api/auth/login`, body, { headers: JSON_HEADERS }), 200);
}

function list(token) {
    record('list', http.get(`${BASE_URL}/api/todos`, auth(token)), 200);
}

function createTodo(token, measured) {
    const body = JSON.stringify({ title: `bench ${exec.vu.idInTest}-${exec.vu.iterationInScenario}` });
    const response = http.post(`${BASE_URL}/api/todos`, body, { ...auth(token), tags: { name: measured ? 'create' : 'prep' } });
    if (measured) {
        record('create', response, 201);
    }
    return response.status === 201 ? response.json('id') : null;
}

function deleteTodo(token, id, measured) {
    const response = http.del(`${BASE_URL}/api/todos/${id}`, null, { ...auth(token), tags: { name: measured ? 'delete' : 'prep' } });
    if (measured) {
        record('delete', response, 204);
    }
}

// Cycles through the user's first ten seeded todos, flipping completed so every PUT changes the row.
function update(token, ids) {
    const i = exec.vu.iterationInScenario;
    const id = ids[i % ids.length];
    const body = JSON.stringify({ title: `todo edited ${i}`, completed: i % 2 === 0 });
    record('update', http.put(`${BASE_URL}/api/todos/${id}`, body, auth(token)), 200);
}

// Each measured create is deleted again (and each measured delete first creates its target),
// so the todo count stays level and no user nears the 1,000 cap at any run length.
const scenarios = {
    login: () => login(),
    list: (token) => list(token),
    create: (token) => {
        const id = createTodo(token, true);
        if (id !== null) {
            deleteTodo(token, id, false);
        }
    },
    update: (token, ids) => update(token, ids),
    delete: (token) => {
        const id = createTodo(token, false);
        if (id !== null) {
            deleteTodo(token, id, true);
        }
    },
};

// Read-heavy mix, fixed rather than random so both backends get the same sequence:
// per 10 iterations, 7 lists, 1 create, 1 update, 1 delete (of a todo this VU created).
const MIXED_CYCLE = ['list', 'list', 'create', 'list', 'list', 'update', 'list', 'list', 'delete', 'list'];
const createdByThisVu = [];

function mixed(token, ids) {
    const step = MIXED_CYCLE[exec.vu.iterationInScenario % MIXED_CYCLE.length];
    if (step === 'list') {
        list(token);
    } else if (step === 'create') {
        const id = createTodo(token, true);
        if (id !== null) {
            createdByThisVu.push(id);
        }
    } else if (step === 'update') {
        update(token, ids);
    } else {
        const id = createdByThisVu.shift();
        if (id !== undefined) {
            deleteTodo(token, id, true);
        }
    }
}

scenarios.mixed = mixed;
if (!scenarios[SCENARIO]) {
    throw new Error(`unknown SCENARIO "${SCENARIO}"; one of: ${Object.keys(scenarios).join(', ')}`);
}

export default function (data) {
    const i = userIndex();
    scenarios[SCENARIO](data.tokens?.[i], data.todoIds?.[i]);
}

export function handleSummary(data) {
    const out = {};
    for (const name of ENDPOINTS) {
        const latency = data.metrics[`latency_${name}`];
        if (!latency) {
            continue;
        }
        out[name] = {
            requests: data.metrics[`reqs_${name}`].values.count,
            rps: data.metrics[`reqs_${name}`].values.rate,
            failedRate: data.metrics[`failed_${name}`].values.rate,
            latencyMs: latency.values,
        };
    }
    const lines = Object.entries(out).map(([name, r]) =>
        `${name}: ${r.rps.toFixed(0)} rps, p50 ${r.latencyMs.med.toFixed(2)} ms, ` +
        `p95 ${r.latencyMs['p(95)'].toFixed(2)} ms, p99 ${r.latencyMs['p(99)'].toFixed(2)} ms, ` +
        `failed ${(r.failedRate * 100).toFixed(2)}%`);
    const files = { stdout: `${SCENARIO}\n  ${lines.join('\n  ')}\n` };
    if (__ENV.SUMMARY) {
        // endedAt marks the end of the timed part, so resource samples can be cut to the same window.
        files[__ENV.SUMMARY] = JSON.stringify({ scenario: SCENARIO, vus: VUS, endedAt: Date.now(), endpoints: out }, null, 2);
    }
    return files;
}
