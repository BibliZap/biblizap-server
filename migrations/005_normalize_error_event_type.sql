-- Unify legacy `/api` error rows under the endpoint-agnostic `api_error` event type
UPDATE bbz_events
SET event_type = 'api_error'
WHERE event_type = 'search_error';
