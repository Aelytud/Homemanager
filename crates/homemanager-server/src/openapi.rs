use axum::Json;
use axum::extract::State;
use serde_json::{Map, Value, json};

use crate::state::AppState;

fn extend_object(dst: &mut Map<String, Value>, src: Value) {
    if let Value::Object(map) = src {
        dst.extend(map);
    }
}

fn components_doc() -> Value {
    json!({
        "securitySchemes": {
            "bearerAuth": {
                "type": "http",
                "scheme": "bearer",
                "bearerFormat": "kt_...",
                "description": "Personal API token created via POST /api/v1/tokens or Settings -> API tokens."
            }
        },
        "schemas": {
            "ProblemDetails": {
                "type": "object",
                "required": ["code", "status"],
                "properties": {
                    "type": { "type": "string" },
                    "title": { "type": "string" },
                    "status": { "type": "integer" },
                    "code": { "type": "string" },
                    "detail": { "type": "string" },
                    "errors": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "field": { "type": "string" },
                                "message": { "type": "string" }
                            }
                        }
                    }
                }
            },
            "CreateTokenRequest": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string", "minLength": 1, "maxLength": 64 },
                    "scopes": {
                        "type": ["array", "null"],
                        "items": { "type": "string" },
                        "description": "Optional permission allow-list; null grants full account access."
                    },
                    "expiresInDays": {
                        "type": ["integer", "null"],
                        "minimum": 1,
                        "maximum": 3650
                    }
                }
            },
            "ApiTokenRecord": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "format": "uuid" },
                    "subject": { "type": "string" },
                    "username": { "type": "string" },
                    "displayName": { "type": ["string", "null"] },
                    "groups": { "type": "array", "items": { "type": "string" } },
                    "name": { "type": "string" },
                    "tokenPrefix": { "type": "string" },
                    "scopes": { "type": ["array", "null"], "items": { "type": "string" } },
                    "expiresAt": { "type": ["string", "null"], "format": "date-time" },
                    "lastUsedAt": { "type": ["string", "null"], "format": "date-time" },
                    "createdAt": { "type": "string", "format": "date-time" }
                }
            },
            "Area": {
                "type": "object",
                "required": ["name", "floor"],
                "properties": {
                    "id": { "type": "string" },
                    "name": { "type": "string" },
                    "floor": { "type": "string" },
                    "icon": { "type": ["string", "null"] }
                }
            },
            "CommandRequest": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": { "type": "string", "example": "turn_on" },
                    "params": { "type": "object" }
                }
            },
            "BatchCommandRequest": {
                "type": "object",
                "required": ["commands"],
                "properties": {
                    "commands": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 100,
                        "items": {
                            "type": "object",
                            "required": ["entityId", "action"],
                            "properties": {
                                "entityId": { "type": "string" },
                                "action": { "type": "string" },
                                "params": { "type": "object" }
                            }
                        }
                    }
                }
            }
        },
        "responses": {
            "ErrorResponse": {
                "description": "RFC 9457 problem details",
                "content": {
                    "application/problem+json": {
                        "schema": { "$ref": "#/components/schemas/ProblemDetails" }
                    }
                }
            }
        }
    })
}

fn core_and_token_paths() -> Value {
    json!({
        "/api/v1/openapi.json": {
            "get": {
                "tags": ["Meta"],
                "operationId": "getOpenApi",
                "summary": "Get OpenAPI 3.1 specification",
                "security": [],
                "responses": { "200": { "description": "OpenAPI JSON document" } }
            }
        },
        "/api/v1/auth/config": {
            "get": { "tags": ["Auth"], "operationId": "getAuthConfig", "summary": "List enabled authentication methods", "security": [], "responses": { "200": { "description": "Auth methods" } } }
        },
        "/api/v1/auth/me": {
            "get": { "tags": ["Auth"], "operationId": "getMe", "summary": "Get authenticated principal", "responses": { "200": { "description": "Current principal" } } }
        },
        "/api/v1/auth/login": {
            "post": { "tags": ["Auth"], "operationId": "localLogin", "summary": "Sign in with local username/password", "security": [], "responses": { "200": { "description": "Signed in" } } }
        },
        "/api/v1/auth/logout": {
            "post": { "tags": ["Auth"], "operationId": "logout", "summary": "End session", "responses": { "200": { "description": "Signed out" } } }
        },
        "/api/v1/instance": {
            "get": { "tags": ["System"], "operationId": "getInstance", "summary": "Get instance metadata", "responses": { "200": { "description": "Instance info" } } }
        },
        "/api/v1/overview": {
            "get": {
                "tags": ["System"],
                "operationId": "getOverview",
                "summary": "Get home summary, power telemetry, and bridge uptime",
                "x-required-permissions": ["home.read"],
                "parameters": [{ "name": "range", "in": "query", "schema": { "type": "string", "enum": ["1h", "24h", "7d", "30d"], "default": "24h" } }],
                "responses": { "200": { "description": "Overview payload" } }
            }
        },
        "/api/v1/dashboards/{id}/design": {
            "post": {
                "tags": ["Dashboards"],
                "operationId": "designDashboard",
                "summary": "Propose cards for a dashboard from the devices of the home; nothing is saved",
                "x-required-permissions": ["home.dashboard.edit"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "requestBody": {
                    "required": true,
                    "content": { "application/json": { "schema": {
                        "type": "object",
                        "properties": {
                            "options": {
                                "type": "object",
                                "properties": {
                                    "size": { "type": "string", "enum": ["compact", "normal", "large"], "default": "normal" },
                                    "show": { "type": "array", "items": { "type": "string" }, "description": "Groups to put on the page" },
                                    "hide": { "type": "array", "items": { "type": "string" }, "description": "Groups to leave out" },
                                    "skipRooms": { "type": "array", "items": { "type": "string" }, "description": "Ids of rooms to leave out" },
                                    "without": { "type": "array", "items": { "type": "string" }, "description": "Single cards to leave out, as `kind` or `kind:id,id`" }
                                }
                            },
                            "wish": { "type": "string", "maxLength": 500, "description": "Plain words, English or German" },
                            "ai": { "type": "boolean", "default": false, "description": "Ask the configured AI for one more proposal" },
                            "style": { "type": "string", "description": "Proposal the AI starts from" }
                        }
                    } } }
                },
                "responses": { "200": { "description": "Finished layouts, and what was understood of the wish" } }
            }
        },
        "/api/v1/dashboards/{id}/missing": {
            "get": {
                "tags": ["Dashboards"],
                "operationId": "missingDevices",
                "summary": "New devices that are not on the dashboard yet, with cards for them",
                "x-required-permissions": ["home.read"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Devices and proposed widgets" } }
            }
        },
        "/api/v1/discovery": {
            "get": {
                "tags": ["Bridges"],
                "operationId": "listDiscovered",
                "summary": "Boards and services found in the network that are not connected yet",
                "x-required-permissions": ["bridges.read"],
                "responses": { "200": { "description": "Found items, the state of the search, and the networks searched with the reason for each" } }
            }
        },
        "/api/v1/discovery/scan": {
            "post": {
                "tags": ["Bridges"],
                "operationId": "scanNetwork",
                "summary": "Search private networks for boards and services",
                "x-required-permissions": ["bridges.manage"],
                "requestBody": {
                    "required": true,
                    "content": { "application/json": { "schema": {
                        "type": "object",
                        "properties": { "networks": { "type": "array", "items": { "type": "string" } } }
                    } } }
                },
                "responses": { "200": { "description": "The search has started" } }
            }
        },
        "/api/v1/discovery/settings": {
            "put": {
                "tags": ["Bridges"],
                "operationId": "updateDiscoverySettings",
                "summary": "Turn the search on or off, add networks, or stay away from some",
                "x-required-permissions": ["bridges.manage"],
                "requestBody": {
                    "required": true,
                    "content": { "application/json": { "schema": {
                        "type": "object",
                        "properties": {
                            "enabled": { "type": "boolean", "description": "Search by itself" },
                            "networks": { "type": "array", "items": { "type": "string" } },
                            "exclude": { "type": "array", "items": { "type": "string" } }
                        }
                    } } }
                },
                "responses": { "200": { "description": "Saved" } }
            }
        },
        "/api/v1/discovery/{id}/ignore": {
            "put": {
                "tags": ["Bridges"],
                "operationId": "ignoreDiscovered",
                "summary": "Do not show something that was found any more",
                "x-required-permissions": ["bridges.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Ignored" } }
            },
            "delete": {
                "tags": ["Bridges"],
                "operationId": "unignoreDiscovered",
                "summary": "Show it again",
                "x-required-permissions": ["bridges.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Shown again" } }
            }
        },
        "/api/v1/bridges/{id}/retry": {
            "post": {
                "tags": ["Bridges"],
                "operationId": "retryBridge",
                "summary": "Try a failed connection again now instead of waiting for the next attempt",
                "x-required-permissions": ["bridges.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "The connection is tried" } }
            }
        },
        "/api/v1/discovery/{id}/add": {
            "post": {
                "tags": ["Bridges"],
                "operationId": "addDiscovered",
                "summary": "Connect something that was found",
                "x-required-permissions": ["bridges.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "requestBody": {
                    "required": true,
                    "content": { "application/json": { "schema": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string" },
                            "areaId": { "type": "string" },
                            "username": { "type": "string" },
                            "password": { "type": "string" },
                            "key": { "type": "string", "description": "API encryption key of an ESPHome board" }
                        }
                    } } }
                },
                "responses": { "200": { "description": "State of the bridge that took it" } }
            }
        },
        "/api/v1/logs": {
            "get": {
                "tags": ["System"],
                "operationId": "getLogs",
                "summary": "List recent event/bridge logs",
                "x-required-permissions": ["logs.read"],
                "parameters": [{ "name": "limit", "in": "query", "schema": { "type": "integer", "default": 200 } }],
                "responses": { "200": { "description": "Log lines" } }
            }
        },
        "/api/v1/tokens": {
            "get": {
                "tags": ["Tokens"],
                "operationId": "listTokens",
                "summary": "List personal API tokens",
                "x-required-permissions": ["tokens.manage"],
                "responses": { "200": { "description": "Token list" } }
            },
            "post": {
                "tags": ["Tokens"],
                "operationId": "createToken",
                "summary": "Create a personal API token (session auth only)",
                "x-required-permissions": ["tokens.manage"],
                "requestBody": {
                    "required": true,
                    "content": { "application/json": { "schema": { "$ref": "#/components/schemas/CreateTokenRequest" } } }
                },
                "responses": { "201": { "description": "Created token and plaintext secret" } }
            }
        },
        "/api/v1/tokens/{id}": {
            "delete": {
                "tags": ["Tokens"],
                "operationId": "revokeToken",
                "summary": "Revoke an API token",
                "x-required-permissions": ["tokens.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string", "format": "uuid" } }],
                "responses": { "204": { "description": "Revoked" } }
            }
        },
        "/api/v1/energy": {
            "get": {
                "tags": ["Energy"],
                "operationId": "getEnergy",
                "summary": "Get live energy flow and historical buckets",
                "x-required-permissions": ["energy.read"],
                "parameters": [{ "name": "range", "in": "query", "schema": { "type": "string", "enum": ["day", "week", "month"], "default": "day" } }],
                "responses": { "200": { "description": "Energy dashboard" } }
            }
        },
        "/api/v1/energy/samples": {
            "post": {
                "tags": ["Energy"],
                "operationId": "recordEnergySample",
                "summary": "Record an energy telemetry sample",
                "x-required-permissions": ["energy.manage"],
                "responses": { "201": { "description": "Sample recorded" } }
            }
        },
        "/api/v1/dashboards/home": {
            "get": { "tags": ["Dashboards"], "operationId": "getHomeDashboard", "summary": "Get saved home dashboard layout", "x-required-permissions": ["home.read"], "responses": { "200": { "description": "Dashboard layout" } } },
            "put": { "tags": ["Dashboards"], "operationId": "saveHomeDashboard", "summary": "Save home dashboard layout", "x-required-permissions": ["home.dashboard.edit"], "responses": { "200": { "description": "Saved layout" } } },
            "delete": { "tags": ["Dashboards"], "operationId": "resetHomeDashboard", "summary": "Reset home dashboard to default", "x-required-permissions": ["home.dashboard.edit"], "responses": { "200": { "description": "Default layout" } } }
        }
    })
}

fn device_and_entity_paths() -> Value {
    json!({
        "/api/v1/areas": {
            "get": { "tags": ["Areas"], "operationId": "listAreas", "summary": "List all rooms/areas", "x-required-permissions": ["devices.read"], "responses": { "200": { "description": "Area list" } } },
            "post": {
                "tags": ["Areas"],
                "operationId": "createArea",
                "summary": "Create a room/area",
                "x-required-permissions": ["devices.manage"],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Area" } } } },
                "responses": { "201": { "description": "Created area" } }
            }
        },
        "/api/v1/areas/{id}": {
            "get": {
                "tags": ["Areas"],
                "operationId": "getArea",
                "summary": "Get a single room/area",
                "x-required-permissions": ["devices.read"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Area detail" } }
            },
            "put": {
                "tags": ["Areas"],
                "operationId": "updateArea",
                "summary": "Update a room/area",
                "x-required-permissions": ["devices.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Area" } } } },
                "responses": { "200": { "description": "Updated area" } }
            },
            "delete": {
                "tags": ["Areas"],
                "operationId": "deleteArea",
                "summary": "Delete a room/area",
                "x-required-permissions": ["devices.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "204": { "description": "Deleted" } }
            }
        },
        "/api/v1/devices": {
            "get": { "tags": ["Devices"], "operationId": "listDevices", "summary": "List all paired devices", "x-required-permissions": ["devices.read"], "responses": { "200": { "description": "Device list" } } }
        },
        "/api/v1/devices/{id}": {
            "get": {
                "tags": ["Devices"],
                "operationId": "getDevice",
                "summary": "Get device and its entities",
                "x-required-permissions": ["devices.read"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Device and entities" } }
            },
            "patch": {
                "tags": ["Devices"],
                "operationId": "updateDevice",
                "summary": "Update device name or room assignment",
                "x-required-permissions": ["devices.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Updated device" } }
            },
            "delete": {
                "tags": ["Devices"],
                "operationId": "deleteDevice",
                "summary": "Remove a device",
                "x-required-permissions": ["devices.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "204": { "description": "Deleted" } }
            }
        },
        "/api/v1/entities": {
            "get": { "tags": ["Entities"], "operationId": "listEntities", "summary": "List all entities", "x-required-permissions": ["devices.read"], "responses": { "200": { "description": "Entity list" } } }
        },
        "/api/v1/entities/commands": {
            "post": {
                "tags": ["Entities"],
                "operationId": "batchCommandEntities",
                "summary": "Execute commands on multiple entities (1..100)",
                "x-required-permissions": ["devices.control"],
                "requestBody": {
                    "required": true,
                    "content": { "application/json": { "schema": { "$ref": "#/components/schemas/BatchCommandRequest" } } }
                },
                "responses": { "200": { "description": "Per-entity command results" } }
            }
        },
        "/api/v1/entities/{id}": {
            "get": {
                "tags": ["Entities"],
                "operationId": "getEntity",
                "summary": "Get a single entity",
                "x-required-permissions": ["devices.read"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Entity detail" } }
            },
            "patch": {
                "tags": ["Entities"],
                "operationId": "updateEntity",
                "summary": "Update entity name, area, or energy role",
                "x-required-permissions": ["devices.manage", "energy.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Updated entity" } }
            },
            "delete": {
                "tags": ["Entities"],
                "operationId": "deleteEntity",
                "summary": "Delete an entity",
                "x-required-permissions": ["devices.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "204": { "description": "Deleted" } }
            }
        },
        "/api/v1/entities/{id}/command": {
            "post": {
                "tags": ["Entities"],
                "operationId": "commandEntity",
                "summary": "Execute a command on an entity",
                "x-required-permissions": ["devices.control"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "requestBody": {
                    "required": true,
                    "content": { "application/json": { "schema": { "$ref": "#/components/schemas/CommandRequest" } } }
                },
                "responses": { "200": { "description": "Updated entity state" } }
            }
        },
        "/api/v1/entities/{id}/history": {
            "get": {
                "tags": ["Entities"],
                "operationId": "getEntityHistory",
                "summary": "Query historical state/numeric points",
                "x-required-permissions": ["devices.read"],
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } },
                    { "name": "range", "in": "query", "schema": { "type": "string", "enum": ["1h", "24h", "7d", "30d"], "default": "24h" } }
                ],
                "responses": { "200": { "description": "History points" } }
            }
        }
    })
}

fn automation_bridge_and_rbac_paths() -> Value {
    json!({
        "/api/v1/automations": {
            "get": { "tags": ["Automations"], "operationId": "listAutomations", "summary": "List automations", "x-required-permissions": ["automations.read"], "responses": { "200": { "description": "Automation list" } } },
            "post": { "tags": ["Automations"], "operationId": "createAutomation", "summary": "Create an automation", "x-required-permissions": ["automations.write"], "responses": { "201": { "description": "Created automation" } } }
        },
        "/api/v1/automations/runs": {
            "get": { "tags": ["Automations"], "operationId": "listAutomationRuns", "summary": "List recent automation runs", "x-required-permissions": ["automations.read"], "responses": { "200": { "description": "Run history" } } }
        },
        "/api/v1/automations/{id}": {
            "get": {
                "tags": ["Automations"],
                "operationId": "getAutomation",
                "summary": "Get a single automation",
                "x-required-permissions": ["automations.read"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Automation detail" } }
            },
            "put": {
                "tags": ["Automations"],
                "operationId": "updateAutomation",
                "summary": "Update an automation",
                "x-required-permissions": ["automations.write"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Updated automation" } }
            },
            "delete": {
                "tags": ["Automations"],
                "operationId": "deleteAutomation",
                "summary": "Delete an automation",
                "x-required-permissions": ["automations.write"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "204": { "description": "Deleted" } }
            }
        },
        "/api/v1/automations/{id}/toggle": {
            "post": {
                "tags": ["Automations"],
                "operationId": "toggleAutomation",
                "summary": "Enable or disable an automation",
                "x-required-permissions": ["automations.trigger"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Toggled automation" } }
            }
        },
        "/api/v1/automations/{id}/trigger": {
            "post": {
                "tags": ["Automations"],
                "operationId": "triggerAutomation",
                "summary": "Manually run an automation",
                "x-required-permissions": ["automations.trigger"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Run result" } }
            }
        },
        "/api/v1/scenes": {
            "get": { "tags": ["Scenes"], "operationId": "listScenes", "summary": "List scenes", "x-required-permissions": ["automations.read"], "responses": { "200": { "description": "Scene list" } } },
            "post": { "tags": ["Scenes"], "operationId": "createScene", "summary": "Create a scene", "x-required-permissions": ["automations.write"], "responses": { "201": { "description": "Created scene" } } }
        },
        "/api/v1/scenes/{id}": {
            "get": {
                "tags": ["Scenes"],
                "operationId": "getScene",
                "summary": "Get a single scene",
                "x-required-permissions": ["automations.read"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Scene detail" } }
            },
            "put": {
                "tags": ["Scenes"],
                "operationId": "updateScene",
                "summary": "Update a scene",
                "x-required-permissions": ["automations.write"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Updated scene" } }
            },
            "delete": {
                "tags": ["Scenes"],
                "operationId": "deleteScene",
                "summary": "Delete a scene",
                "x-required-permissions": ["automations.write"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "204": { "description": "Deleted" } }
            }
        },
        "/api/v1/scenes/{id}/activate": {
            "post": {
                "tags": ["Scenes"],
                "operationId": "activateScene",
                "summary": "Activate a scene",
                "x-required-permissions": ["automations.trigger"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Activated" } }
            }
        },
        "/api/v1/home/{file}": {
            "get": {
                "tags": ["Config"],
                "operationId": "getHomeFile",
                "summary": "Read raw YAML for areas, automations, or scenes",
                "x-required-permissions": ["devices.read", "automations.read"],
                "parameters": [{ "name": "file", "in": "path", "required": true, "schema": { "type": "string", "enum": ["areas", "automations", "scenes"] } }],
                "responses": { "200": { "description": "YAML contents" } }
            },
            "put": {
                "tags": ["Config"],
                "operationId": "putHomeFile",
                "summary": "Validate, write, and reload areas/automations/scenes YAML",
                "x-required-permissions": ["devices.manage", "automations.write"],
                "parameters": [{ "name": "file", "in": "path", "required": true, "schema": { "type": "string", "enum": ["areas", "automations", "scenes"] } }],
                "responses": { "200": { "description": "Saved and reloaded" } }
            }
        },
        "/api/v1/bridges": {
            "get": { "tags": ["Bridges"], "operationId": "listBridges", "summary": "List protocol bridges and live status", "x-required-permissions": ["bridges.read"], "responses": { "200": { "description": "Bridge list" } } }
        },
        "/api/v1/bridges/configs": {
            "get": { "tags": ["Bridges"], "operationId": "listBridgeConfigs", "summary": "List effective bridge configurations", "x-required-permissions": ["bridges.read"], "responses": { "200": { "description": "Bridge configs" } } }
        },
        "/api/v1/bridges/{id}/config": {
            "put": {
                "tags": ["Bridges"],
                "operationId": "updateBridgeConfig",
                "summary": "Update and reload a protocol bridge",
                "x-required-permissions": ["bridges.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Updated bridge" } }
            },
            "delete": {
                "tags": ["Bridges"],
                "operationId": "deleteBridgeConfig",
                "summary": "Reset dynamic bridge config override",
                "x-required-permissions": ["bridges.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Reset bridge" } }
            }
        },
        "/api/v1/bridges/{id}/pair": {
            "post": {
                "tags": ["Bridges"],
                "operationId": "pairBridge",
                "summary": "Trigger permit-join or Matter/Z-Wave pairing",
                "x-required-permissions": ["bridges.manage"],
                "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Pairing started" } }
            }
        },
        "/api/v1/topology": {
            "get": { "tags": ["Bridges"], "operationId": "getTopology", "summary": "Get merged mesh topology graph", "x-required-permissions": ["bridges.read"], "responses": { "200": { "description": "Topology graph" } } }
        },
        "/api/v1/ws": {
            "get": { "tags": ["Realtime"], "operationId": "connectWs", "summary": "WebSocket stream for events and entity commands", "x-required-permissions": ["home.read"], "responses": { "101": { "description": "WebSocket upgrade" } } }
        },
        "/api/v1/rbac/permissions": {
            "get": { "tags": ["RBAC"], "operationId": "listRbacPermissions", "summary": "List application permission catalog", "responses": { "200": { "description": "Permission catalog" } } }
        },
        "/api/v1/rbac/groups": {
            "get": { "tags": ["RBAC"], "operationId": "listRbacGroups", "summary": "List RBAC permission groups", "x-required-permissions": ["rbac.read"], "responses": { "200": { "description": "Groups" } } }
        },
        "/api/v1/rbac/groups/{name}": {
            "put": {
                "tags": ["RBAC"],
                "operationId": "upsertRbacGroup",
                "summary": "Create or update an RBAC permission group",
                "x-required-permissions": ["rbac.manage"],
                "parameters": [{ "name": "name", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Updated group" } }
            },
            "delete": {
                "tags": ["RBAC"],
                "operationId": "deleteRbacGroup",
                "summary": "Delete an RBAC permission group",
                "x-required-permissions": ["rbac.manage"],
                "parameters": [{ "name": "name", "in": "path", "required": true, "schema": { "type": "string" } }],
                "responses": { "200": { "description": "Deleted" } }
            }
        }
    })
}

/// Generates the `OpenAPI` 3.1.0 specification for the Homemanager HTTP/WebSocket API.
#[must_use]
pub fn openapi_document(public_url: Option<&str>) -> Value {
    let servers = public_url.filter(|s| !s.trim().is_empty()).map_or_else(
        || vec![json!({ "url": "/" })],
        |u| vec![json!({ "url": u })],
    );

    let mut paths = Map::new();
    extend_object(&mut paths, core_and_token_paths());
    extend_object(&mut paths, device_and_entity_paths());
    extend_object(&mut paths, automation_bridge_and_rbac_paths());

    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Homemanager API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Smart-home, protocol bridges, energy telemetry, automations, and scenes control plane. Authenticate with session cookies or `Authorization: Bearer kt_...` personal API tokens."
        },
        "servers": servers,
        "security": [{ "bearerAuth": [] }],
        "components": components_doc(),
        "paths": Value::Object(paths)
    })
}

pub async fn get_openapi(State(state): State<AppState>) -> Json<Value> {
    let public_url = state
        .config
        .server
        .public_url
        .as_ref()
        .map(ToString::to_string);
    Json(openapi_document(public_url.as_deref()))
}
