ALTER TABLE users ADD COLUMN role TEXT NOT NULL DEFAULT 'viewer'
    CHECK (role IN ('admin', 'operator', 'viewer'));
UPDATE users SET role = 'admin' WHERE is_admin != 0;
ALTER TABLE users DROP COLUMN is_admin;
ALTER TABLE users ADD COLUMN active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1));

CREATE TRIGGER keep_last_admin BEFORE UPDATE OF role, active ON users
WHEN OLD.role = 'admin' AND OLD.active AND (NEW.role != 'admin' OR NOT NEW.active)
 AND NOT EXISTS (SELECT 1 FROM users WHERE id != OLD.id AND role = 'admin' AND active)
BEGIN
    SELECT RAISE(ABORT, 'last active admin');
END;

CREATE TRIGGER revoke_user_sessions AFTER UPDATE OF active, password_hash ON users
WHEN NOT NEW.active OR NEW.password_hash != OLD.password_hash
BEGIN
    DELETE FROM sessions WHERE user_id = NEW.id;
END;
