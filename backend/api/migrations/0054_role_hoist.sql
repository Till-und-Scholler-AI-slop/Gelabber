-- GEL-321: a role can list its members apart in the member list ("In der
-- Mitgliederliste getrennt anzeigen"). Online members are grouped under
-- their highest such role; everyone else stays under their presence.
ALTER TABLE server_roles ADD COLUMN hoist BOOLEAN NOT NULL DEFAULT false;
