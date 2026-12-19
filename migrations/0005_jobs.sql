CREATE TABLE jobs (
    id INTEGER PRIMARY KEY,
    requester_id INTEGER NOT NULL REFERENCES users(id),
    action TEXT NOT NULL CHECK (action = 'check_health'),
    status TEXT NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','running','succeeded','failed')),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    started_at INTEGER,
    finished_at INTEGER,
    error TEXT CHECK (error IN ('unreachable','action_failed','interrupted')),
    CHECK ((status = 'queued') = (started_at IS NULL)),
    CHECK ((status IN ('succeeded','failed')) = (finished_at IS NOT NULL)),
    CHECK ((status = 'failed') = (error IS NOT NULL))
);
CREATE INDEX jobs_pending ON jobs(id) WHERE status = 'queued';

CREATE TABLE job_audit (
    id INTEGER PRIMARY KEY,
    job_id INTEGER NOT NULL REFERENCES jobs(id),
    requester_id INTEGER NOT NULL,
    action TEXT NOT NULL,
    result TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE TRIGGER audit_job_request AFTER INSERT ON jobs BEGIN
    INSERT INTO job_audit(job_id, requester_id, action, result)
    VALUES (NEW.id, NEW.requester_id, NEW.action, 'queued');
END;
CREATE TRIGGER audit_job_result AFTER UPDATE OF status ON jobs
WHEN NEW.status IN ('succeeded','failed') BEGIN
    INSERT INTO job_audit(job_id, requester_id, action, result)
    VALUES (NEW.id, NEW.requester_id, NEW.action, coalesce(NEW.error, 'healthy'));
END;
