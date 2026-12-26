-- @feature observability-ui
-- @spec docs/features/observability-ui.md
-- @feature remote-connectivity
-- @spec docs/features/remote-connectivity.md
module Runners exposing (view)

import Html exposing (Html, a, code, details, div, h2, h3, li, p, section, small, span, summary, text, ul)
import Html.Attributes exposing (attribute, class, href)
import Html.Keyed as Keyed
import Wire exposing (Document, Row)


view : (String -> Html msg) -> (String -> String) -> Document -> Html msg
view timestamp history document =
    section [ class "panel runners", attribute "aria-label" "Runner inventory" ]
        [ div [ class "panel-heading" ] [ h2 [] [ text "Registered runners" ] ]
        , if List.isEmpty document.rows then
            p [ class "panel-empty" ] [ text "No runners are registered for this project." ]

          else
            Keyed.node "ul" [ class "runner-list" ]
                (List.map (\runner -> ( runner.id, runnerRow timestamp history runner )) document.rows)
        ]


runnerRow : (String -> Html msg) -> (String -> String) -> Row -> Html msg
runnerRow timestamp history runner =
    let
        lastContact =
            Wire.str "last_contact_at" runner.body
    in
    li []
        [ details []
            [ summary [ class "runner-summary" ]
                [ span [ class "runner-identity" ]
                    [ text runner.title
                    , small [ class "muted" ] [ text (Wire.str "group" runner.body) ]
                    ]
                , span [ class "runner-state" ] [ text (stateLabel (Wire.str "state" runner.body)) ]
                , span [ class "runner-contact muted" ]
                    [ small [] [ text "Last contact" ]
                    , if lastContact == "" then text "None recorded" else timestamp lastContact
                    ]
                ]
            , div [ class "runner-evidence", attribute "role" "group", attribute "aria-label" "Runner evidence" ]
                [ div [] [ small [ class "muted" ] [ text "Runner ID" ], code [] [ text runner.id ] ]
                , stamp timestamp "Registered" "created_at" runner
                , stamp timestamp "Certificate expires" "certificate_expires_at" runner
                , stamp timestamp "Drain requested" "draining_since" runner
                , stamp timestamp "Revoked" "revoked_at" runner
                , attemptEvidence runner
                ]
            , advertisements timestamp runner
            , p [ class "runner-advertisements" ] [ a [ class "trace-link", href (history runner.id) ] [ text "Hook runs on this runner" ] ]
            ]
        ]


attemptEvidence : Row -> Html msg
attemptEvidence runner =
    case Wire.str "active_attempt_id" runner.body of
        "" ->
            text ""

        identity ->
            div [] [ small [ class "muted" ] [ text "Active attempt in this project" ], code [] [ text identity ] ]


advertisements : (String -> Html msg) -> Row -> Html msg
advertisements timestamp runner =
    let
        routes = Wire.list "advertised_routes" runner.body

        route body =
            li []
                [ div [] [ text (Wire.str "capability" body), small [ class "muted" ] [ text (Wire.str "project" body) ] ]
                , div [] [ small [ class "muted" ] [ text "Policy revision" ], code [] [ text (Wire.str "policy_revision" body) ] ]
                , div [] [ small [ class "muted" ] [ text "Observed" ], timestamp (Wire.str "observed_at" body) ]
                ]
    in
    div [ class "runner-advertisements" ]
        [ h3 [] [ text "Observed capabilities" ]
        , if List.isEmpty routes then
            p [ class "muted" ] [ text "No capability offers have been observed for this project." ]
          else
            ul [] (List.map route routes)
        ]


stamp : (String -> Html msg) -> String -> String -> Row -> Html msg
stamp timestamp label key runner =
    case Wire.str key runner.body of
        "" ->
            text ""

        value ->
            div [] [ small [ class "muted" ] [ text label ], timestamp value ]


stateLabel : String -> String
stateLabel state =
    case state of
        "awaiting_contact" ->
            "Awaiting contact"

        "recently_observed" ->
            "Recent contact"

        "stale" ->
            "Stale contact"

        "draining" ->
            "Draining"

        "revoked" ->
            "Revoked"

        _ ->
            "Unknown state"
