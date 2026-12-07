-- @feature tickets
-- @spec docs/features/tickets.md
-- @feature observability-ui
-- @spec docs/features/observability-ui.md
-- @boundary ticket-evidence: render bounded ticket records and dispatch typed links over browser reads.


module Tickets exposing (Field(..), Scope, backlinks, backlinksQuery, detailView, empty, entryElement, fields, listView, parseScope, query, set, toolbar)

import Dict exposing (Dict)
import Html exposing (Html, a, article, button, div, form, h2, h3, input, label, li, ol, p, section, small, span, strong, text, ul)
import Html.Attributes exposing (attribute, class, disabled, href, id, name, tabindex, type_, value)
import Html.Events exposing (onInput, onSubmit)
import Icon
import Json.Decode as D
import Json.Encode as E
import Wire exposing (Document)


type alias Scope =
    { search : String
    , repository : String
    , feature : String
    , entry : String
    }


type Field
    = Search
    | Repository
    | Feature


empty : Scope
empty =
    Scope "" "" "" ""


set : Field -> String -> Scope -> Scope
set field content scope =
    case field of
        Search ->
            { scope | search = content }

        Repository ->
            { scope | repository = content }

        Feature ->
            { scope | feature = content }


parseScope : Dict String String -> Scope
parseScope params =
    let
        param key =
            Dict.get key params |> Maybe.withDefault ""
    in
    Scope (param "q") (param "repository") (param "feature") (param "entry")


fields : Scope -> List ( String, String )
fields scope =
    nonempty
        [ ( "q", scope.search )
        , ( "repository", scope.repository )
        , ( "feature", scope.feature )
        , ( "entry", scope.entry )
        ]


nonempty : List ( String, String ) -> List ( String, String )
nonempty =
    List.filter (Tuple.second >> String.isEmpty >> not)


type alias Query =
    { kind : String, fields : List ( String, E.Value ) }


query : Maybe String -> Scope -> Query
query ticketId scope =
    case ticketId of
        Just ticket ->
            Query "ticket_get"
                (( "ticket_id", E.string ticket )
                    :: List.map (Tuple.mapSecond E.string) (nonempty [ ( "entry_id", scope.entry ) ])
                )

        Nothing ->
            Query "ticket_search"
                [ ( "filter"
                  , E.object
                        (List.map (Tuple.mapSecond E.string) (nonempty [ ( "query", String.trim scope.search ) ])
                            ++ (if String.trim scope.repository == "" || String.trim scope.feature == "" then
                                    []

                                else
                                    [ ( "feature", E.object [ ( "repository", E.string (String.trim scope.repository) ), ( "key", E.string (String.trim scope.feature) ) ] ) ]
                               )
                        )
                  )
                ]


backlinksQuery : D.Value -> Query
backlinksQuery target =
    Query "ticket_backlinks" [ ( "target", target ) ]


toolbar : (Field -> String -> msg) -> msg -> Bool -> Scope -> Html msg
toolbar change apply loading scope =
    form [ class "toolbar ticket-filters", attribute "aria-label" "Ticket search", onSubmit apply ]
        [ filterInput "Search tickets" "ticket-query" "search" (change Search) scope.search
        , filterInput "Repository" "ticket-repository" "text" (change Repository) scope.repository
        , filterInput "Feature key" "ticket-feature" "text" (change Feature) scope.feature
        , button [ type_ "submit", disabled (loading || incompleteFeature scope) ] [ Icon.view Icon.Search, text "Search" ]
        , if incompleteFeature scope then
            small [ attribute "role" "status" ] [ text "Enter both a repository and feature key to use a feature filter." ]

          else
            text ""
        ]


incompleteFeature : Scope -> Bool
incompleteFeature scope =
    String.isEmpty (String.trim scope.repository) /= String.isEmpty (String.trim scope.feature)


filterInput : String -> String -> String -> (String -> msg) -> String -> Html msg
filterInput caption key kind onChange current =
    label [ class "scope-control" ]
        [ span [ class "muted" ] [ text caption ]
        , input [ type_ kind, name key, value current, onInput onChange ] []
        ]


type alias Links =
    { ticket : String -> String -> String
    , feature : String -> String -> String
    , record : D.Value -> Maybe String
    }


listView : Links -> (String -> Html msg) -> Document -> Html msg
listView links timeView doc =
    let
        hits =
            Wire.list "items" doc.root
    in
    section [ class "panel ticket-results", attribute "aria-label" "Tickets" ]
        [ if List.isEmpty hits then
            p [ class "panel-empty" ] [ text "No tickets match this search." ]

          else
            ul [ class "ticket-list" ] (List.map (searchHit links timeView) hits)
        ]


searchHit : Links -> (String -> Html msg) -> D.Value -> Html msg
searchHit links timeView hit =
    let
        ticket =
            Wire.field "ticket" hit

        ticketId =
            Wire.str "id" ticket

        matched =
            Wire.field "matching_entry" hit
    in
    li [ class "ticket-hit" ]
        [ div [ class "ticket-heading-line" ]
            [ a [ href (links.ticket ticketId "") ] [ strong [] [ text (Wire.str "title" ticket) ] ]
            , small [ class "muted" ] [ timeView (Wire.str "created_at" ticket) ]
            ]
        , p [ class "ticket-preview" ] [ text (preview (Wire.str "summary" ticket)) ]
        , if matched == E.null then
            text ""

          else
            a [ class "ticket-match", href (links.ticket ticketId (Wire.str "id" matched)) ]
                [ small [] [ text (entryLabel (Wire.str "kind" matched) ++ " match") ]
                , text (preview (Wire.str "body" matched))
                ]
        , features links (Wire.list "features" hit)
        ]


preview : String -> String
preview body =
    if String.length body > 280 then
        String.left 280 body ++ "…"

    else
        body


features : Links -> List D.Value -> Html msg
features links tags =
    if List.isEmpty tags then
        text ""

    else
        ul [ class "ticket-features", attribute "aria-label" "Features" ]
            (List.map
                (\tag ->
                    let
                        repository =
                            Wire.str "repository" tag

                        key =
                            Wire.str "key" tag
                    in
                    li [] [ a [ href (links.feature repository key), attribute "title" repository ] [ text key ] ]
                )
                tags
            )


detailView : Links -> (String -> Html msg) -> String -> Document -> Html msg
detailView links timeView focusedId doc =
    let
        ticket =
            Wire.field "ticket" doc.root

        ticketId =
            Wire.str "id" ticket

        latestPlan =
            Wire.field "plan" doc.root

        focusedEntry =
            Wire.field "selected_entry" doc.root

        entries =
            Wire.list "entries" doc.root

        inHistory entry =
            List.any (Wire.str "id" >> (==) (Wire.str "id" entry)) entries
    in
    div [ class "ticket-detail" ]
        [ article [ class "panel ticket-content" ]
            [ h2 [] [ text (Wire.str "title" ticket) ]
            , div [ class "ticket-meta muted" ]
                [ span [] [ text ("Recorded by " ++ actor ticket) ]
                , timeView (Wire.str "created_at" ticket)
                , small [] [ text ticketId ]
                ]
            , p [ class "ticket-prose" ] [ text (Wire.str "summary" ticket) ]
            , features links (Wire.list "features" doc.root)
            , evidence links doc.root
            ]
        , if latestPlan == E.null then
            text ""

          else
            section [ class "panel ticket-current-plan" ]
                [ h3 [] [ text "Latest plan" ]
                , entryView links
                    timeView
                    ticketId
                    (if inHistory latestPlan then
                        ""

                     else
                        focusedId
                    )
                    latestPlan
                ]
        , if focusedEntry == E.null || inHistory focusedEntry || Wire.str "id" latestPlan == focusedId then
            text ""

          else
            section [ class "panel ticket-entry-focus" ]
                [ h3 [] [ text "Linked entry" ]
                , entryView links timeView ticketId focusedId focusedEntry
                ]
        , section [ class "panel ticket-history-panel" ]
            [ h3 [] [ text "History" ]
            , if List.isEmpty entries then
                p [ class "panel-empty" ] [ text "No entries have been recorded." ]

              else
                ol [ class "ticket-history" ] (List.map (\entry -> li [] [ entryView links timeView ticketId focusedId entry ]) entries)
            ]
        ]


actor : D.Value -> String
actor =
    Wire.field "actor" >> Wire.str "agent"


entryElement : String -> String
entryElement entryId =
    "ticket-entry-" ++ entryId


entryView : Links -> (String -> Html msg) -> String -> String -> D.Value -> Html msg
entryView links timeView ticketId selectedId entry =
    let
        entryId =
            Wire.str "id" entry

        active =
            selectedId /= "" && entryId == selectedId

        focusAttributes =
            if active then
                [ id (entryElement entryId), tabindex -1 ]

            else
                []
    in
    div
        (class
            (if active then
                "ticket-entry ticket-entry-active"

             else
                "ticket-entry"
            )
            :: focusAttributes
        )
        [ div [ class "ticket-heading-line" ]
            [ a [ href (links.ticket ticketId entryId), class "ticket-entry-link" ]
                [ strong [] [ text (entryLabel (Wire.str "kind" entry)) ] ]
            , div [ class "ticket-meta muted" ] [ span [] [ text (actor entry) ], timeView (Wire.str "created_at" entry) ]
            ]
        , p [ class "ticket-prose" ] [ text (Wire.str "body" entry) ]
        , evidence links entry
        ]


entryLabel : String -> String
entryLabel kind =
    case kind of
        "plan" ->
            "Plan"

        "addendum" ->
            "Addendum"

        "resolution" ->
            "Resolution"

        _ ->
            "Comment"


evidence : Links -> D.Value -> Html msg
evidence links record =
    let
        relations =
            Wire.list "links" record

        more =
            D.decodeValue (D.field "more_links" D.bool) record == Ok True
    in
    div []
        [ if List.isEmpty relations then
            text ""

          else
            ul [ class "ticket-evidence", attribute "aria-label" "Linked evidence" ]
                (List.map (Wire.field "target" >> evidenceLink links >> List.singleton >> li []) relations)
        , if more then
            small [ class "muted" ] [ text "Additional links were recorded. Search by linked record to find them." ]

          else
            text ""
        ]


evidenceLink : Links -> D.Value -> Html msg
evidenceLink links target =
    let
        kind =
            Wire.str "kind" target

        caption =
            targetName kind ++ " " ++ targetId target
    in
    case links.record target of
        Just url ->
            a [ href url ] [ text caption ]

        Nothing ->
            let
                url =
                    Wire.str "url" target
            in
            if List.member kind [ "external_issue", "external_pull_request" ] && (String.startsWith "https://" url || String.startsWith "http://" url) then
                a [ href url ] [ text caption ]

            else
                span [ class "muted" ] [ text caption ]


targetName : String -> String
targetName kind =
    case kind of
        "sos_issue" ->
            "SOS issue"

        "sos_report" ->
            "SOS report"

        "code_concern" ->
            "Code concern"

        "audit_run" ->
            "Audit run"

        "external_issue" ->
            "Issue"

        "external_pull_request" ->
            "Pull request"

        "eval" ->
            "Evaluation"

        _ ->
            String.toUpper (String.left 1 kind) ++ String.dropLeft 1 kind


targetId : D.Value -> String
targetId target =
    [ Wire.str "id" target
    , Wire.str "id" (Wire.field "subject" target)
    , Wire.str "event_id" (Wire.field "reference" target)
    , Wire.str "trace_id" (Wire.field "reference" target)
    ]
        |> List.filter (String.isEmpty >> not)
        |> List.head
        |> Maybe.withDefault ""


backlinks : (String -> String -> String) -> Document -> Html msg
backlinks linkTo doc =
    let
        related =
            Wire.list "items" doc.root
    in
    if List.isEmpty related then
        text ""

    else
        section [ class "ticket-backlinks", attribute "aria-label" "Linked tickets" ]
            [ h3 [] [ text "Linked tickets" ]
            , ul [ class "ticket-evidence" ] (List.map (backlink linkTo) related)
            , if doc.next /= Nothing then
                small [ class "muted" ] [ text "More linked tickets are available through the Nexus backlinks command." ]

              else
                text ""
            ]


backlink : (String -> String -> String) -> D.Value -> Html msg
backlink linkTo relation =
    let
        ticketId =
            Wire.str "ticket_id" relation

        entryId =
            Wire.str "entry_id" relation
    in
    li []
        [ a [ href (linkTo ticketId entryId) ]
            [ text ticketId
            , if entryId == "" then
                text ""

              else
                small [] [ text (" · " ++ entryId) ]
            ]
        ]
