//! Works the HTTP contract out from the models, once they are read.

use super::address::{address_of, address_of_member, query_of_selection};
use super::collection_changes::{ChangeReader, CollectionChange};
use super::faults::{faults_of_model, marks_outside_models};
use super::shared_routes::warnings_of_shared_routes;
use super::state_function_readings::{reading_of_state_function, StateFunctionReading};
use crate::extract::functional_model::element_kind::{element_id, ElementKind};
use crate::extract::functional_model::tla::actors::{actors_of, readers_of, DeclaredActors};
use crate::extract::functional_model::tla::aggregates::{
    held_aggregates, HeldAggregates, NoAggregate,
};
use crate::extract::functional_model::tla::classification::ClassifiedStatements;
use crate::extract::functional_model::tla::mark::MarkKind;
use crate::extract::functional_model::tla::module_set::{Heading, ModuleSet, StatementId};
use crate::extract::functional_model::tla::named_statements::NamedStatements;
use crate::extract::functional_model::tla::value_tracer::ReadBodies;
use crate::model::{
    Actor, ActorKind, ElementWithoutRoute, HttpContract, HttpContractFault, HttpContractFaultKind,
    HttpMethod, HttpRoute, ModelFault, ReasonWithoutRoute, TlaPlace,
};
use std::collections::{BTreeMap, BTreeSet};

/// What the HTTP contract follows from.
pub struct HttpContractDerivation<'s, 'a> {
    pub module_set: &'s ModuleSet<'a>,
    pub named_statements: &'s NamedStatements,
    pub classified_statements: &'s ClassifiedStatements,
    pub declared_actors: &'s DeclaredActors,
    pub model_faults: &'s [ModelFault],
}

/// What the formulas say that the routes follow from.
struct ReadFormulas<'a> {
    bodies: ReadBodies<'a>,
    /// Without the variables whose aggregates cannot be told.
    aggregates_by_variable: BTreeMap<StatementId, HeldAggregates>,
    /// What each state function that somebody reads gives.
    reading_by_state_function: BTreeMap<StatementId, StateFunctionReading>,
}

impl<'a> HttpContractDerivation<'_, 'a> {
    /// The contract of all the models together; `None` when there is no model.
    pub fn http_contract(&self) -> Option<HttpContract> {
        let has_model: bool = (0..self.module_set.modules().len())
            .any(|module_index: usize| self.module_set.is_model(module_index));
        if !has_model {
            return None;
        }
        let mut http_contract: HttpContract = HttpContract {
            faults: faults_of_model(self.module_set, self.model_faults),
            ..HttpContract::default()
        };
        http_contract
            .faults
            .extend(marks_outside_models(self.module_set));
        let formulas: ReadFormulas = self.read_formulas(&mut http_contract.faults);
        for id in self.elements_in_order_of_files() {
            match self.classified_statements.element_kind(id) {
                Some(ElementKind::Variable) => self.add_variable(&mut http_contract, id, &formulas),
                Some(ElementKind::StateFunction) => {
                    self.add_state_function(&mut http_contract, id, &formulas)
                }
                Some(ElementKind::Action) => self.add_action(&mut http_contract, id, &formulas),
                _ => {}
            }
        }
        http_contract
            .routes
            .sort_by(|one: &HttpRoute, other: &HttpRoute| {
                (&one.address, &one.query, one.method).cmp(&(
                    &other.address,
                    &other.query,
                    other.method,
                ))
            });
        http_contract
            .faults
            .sort_by(|one: &HttpContractFault, other: &HttpContractFault| {
                (&one.place.file, one.place.line).cmp(&(&other.place.file, other.place.line))
            });
        http_contract.warnings = warnings_of_shared_routes(
            &http_contract.routes,
            &self.written_element_by_id(),
            &self.changed_ids_by_action(),
        );
        Some(http_contract)
    }

    fn read_formulas(&self, faults: &mut Vec<HttpContractFault>) -> ReadFormulas<'a> {
        let bodies: ReadBodies = ReadBodies::new(self.module_set);
        let aggregates_by_variable: BTreeMap<StatementId, HeldAggregates> =
            self.aggregates_by_variable(faults);
        let reading_by_state_function: BTreeMap<StatementId, StateFunctionReading> = self
            .classified_statements
            .elements_of(ElementKind::StateFunction)
            .into_iter()
            .filter(|id: &StatementId| self.has_reader(*id))
            .map(|id: StatementId| {
                let reading: StateFunctionReading = reading_of_state_function(
                    self.module_set,
                    &bodies,
                    &aggregates_by_variable,
                    id,
                );
                (id, reading)
            })
            .collect();
        ReadFormulas {
            bodies,
            aggregates_by_variable,
            reading_by_state_function,
        }
    }

    /// The elements that may have a route, as the text of the contract writes them: `action LendBook`.
    fn written_element_by_id(&self) -> BTreeMap<String, String> {
        let kinds_as_written: [(ElementKind, &str); 3] = [
            (ElementKind::Variable, "variable"),
            (ElementKind::Action, "action"),
            (ElementKind::StateFunction, "computed"),
        ];
        let mut written_element_by_id: BTreeMap<String, String> = BTreeMap::new();
        for (kind, written_kind) in kinds_as_written {
            for id in self.classified_statements.elements_of(kind) {
                written_element_by_id.insert(
                    self.element_id(id, kind),
                    format!("{written_kind} {}", self.name(id)),
                );
            }
        }
        written_element_by_id
    }

    /// The variables that each action changes, by the id of its node.
    fn changed_ids_by_action(&self) -> BTreeMap<String, BTreeSet<StatementId>> {
        self.classified_statements
            .elements_of(ElementKind::Action)
            .into_iter()
            .map(|id: StatementId| {
                (
                    self.element_id(id, ElementKind::Action),
                    self.named_statements.variables_changed(id),
                )
            })
            .collect()
    }

    fn elements_in_order_of_files(&self) -> Vec<StatementId> {
        let mut ids: Vec<StatementId> = self
            .classified_statements
            .classification_by_id
            .keys()
            .copied()
            .collect();
        ids.sort_by_key(|id: &StatementId| (id.module_index, self.module_set.heading(*id).line));
        ids
    }

    /// The variables whose aggregates can be told; the others are reported.
    fn aggregates_by_variable(
        &self,
        faults: &mut Vec<HttpContractFault>,
    ) -> BTreeMap<StatementId, HeldAggregates> {
        let mut aggregates_by_variable: BTreeMap<StatementId, HeldAggregates> = BTreeMap::new();
        for id in self
            .classified_statements
            .elements_of(ElementKind::Variable)
        {
            let held: Result<HeldAggregates, NoAggregate> = held_aggregates(self.module_set, id);
            match held {
                Ok(held_aggregates) => {
                    aggregates_by_variable.insert(id, held_aggregates);
                }
                Err(no_aggregate) => faults.push(self.fault_of_element(
                    id,
                    HttpContractFaultKind::VariableWithoutAggregate,
                    &no_aggregate.to_string(),
                )),
            }
        }
        aggregates_by_variable
    }

    /// A served variable is read: a collection as a list and one member at a time, both with what the
    /// state functions that join it say of each member. One whose aggregates cannot be told, or whose
    /// readers are wrong, is reported already.
    fn add_variable(
        &self,
        http_contract: &mut HttpContract,
        id: StatementId,
        formulas: &ReadFormulas,
    ) {
        if !self.has_reader(id) {
            return;
        }
        let Some(held_aggregates) = formulas.aggregates_by_variable.get(&id) else {
            return;
        };
        let name: &str = self.name(id);
        let addresses: Vec<String> = match held_aggregates {
            HeldAggregates::One => vec![address_of(name)],
            HeldAggregates::Collection => vec![address_of(name), address_of_member(name)],
        };
        let joined_element_ids: Vec<String> = self.joined_element_ids(id, formulas);
        for address in addresses {
            http_contract.routes.push(HttpRoute {
                method: HttpMethod::Get,
                address,
                query: None,
                element_id: self.element_id(id, ElementKind::Variable),
                joined_element_ids: joined_element_ids.clone(),
            });
        }
    }

    /// The state functions that give one record per member of a collection, in the order of the files.
    /// One that is at fault is left out.
    fn joined_element_ids(
        &self,
        collection_id: StatementId,
        formulas: &ReadFormulas,
    ) -> Vec<String> {
        let wanted_reading: StateFunctionReading =
            StateFunctionReading::RecordPerMemberOf { collection_id };
        formulas
            .reading_by_state_function
            .iter()
            .filter(|(id, reading): &(&StatementId, &StateFunctionReading)| {
                **reading == wanted_reading && self.fault_of_joining(**id, collection_id).is_none()
            })
            .map(|(id, _): (&StatementId, &StateFunctionReading)| {
                self.element_id(*id, ElementKind::StateFunction)
            })
            .collect()
    }

    fn add_state_function(
        &self,
        http_contract: &mut HttpContract,
        id: StatementId,
        formulas: &ReadFormulas,
    ) {
        let element_id: String = self.element_id(id, ElementKind::StateFunction);
        let Some(reading) = formulas.reading_by_state_function.get(&id) else {
            if !self.is_served(id) {
                http_contract
                    .elements_without_route
                    .push(ElementWithoutRoute {
                        element_id,
                        reason: ReasonWithoutRoute::NotServed,
                    });
            }
            return;
        };
        let (address, query): (String, Option<String>) = match reading {
            StateFunctionReading::SelectionOf { variable_id } => (
                address_of(self.name(*variable_id)),
                Some(query_of_selection(self.name(id))),
            ),
            StateFunctionReading::RecordPerMemberOf { collection_id } => {
                // It has no route of its own: those of the collection name it.
                http_contract
                    .faults
                    .extend(self.fault_of_joining(id, *collection_id));
                return;
            }
            StateFunctionReading::OfItsOwn => (address_of(self.name(id)), None),
        };
        http_contract.routes.push(HttpRoute {
            method: HttpMethod::Get,
            address,
            query,
            element_id,
            joined_element_ids: vec![],
        });
    }

    /// Why a state function cannot join the routes of a collection: nobody reads the collection, or
    /// not everybody who reads the state function does. A collection whose `@served` names nobody who
    /// may read it is reported already.
    fn fault_of_joining(
        &self,
        id: StatementId,
        collection_id: StatementId,
    ) -> Option<HttpContractFault> {
        let collection_name: &str = self.name(collection_id);
        if !self.is_served(collection_id) {
            return Some(self.fault_of_element(
                id,
                HttpContractFaultKind::JoinsUnservedCollection,
                &format!("joins a collection that is not served: {collection_name}"),
            ));
        }
        let readers_of_collection: Vec<String> = self.reader_names(collection_id);
        let other_readers: Vec<String> = self
            .reader_names(id)
            .into_iter()
            .filter(|reader_name: &String| !readers_of_collection.contains(reader_name))
            .collect();
        if readers_of_collection.is_empty() || other_readers.is_empty() {
            return None;
        }
        Some(self.fault_of_element(
            id,
            HttpContractFaultKind::JoinedForOtherReaders,
            &format!(
                "joins the collection {collection_name}, which is not served to all its readers: {}",
                other_readers.join(", ")
            ),
        ))
    }

    /// An action that a person or a service does changes the variable at whose address it is.
    fn add_action(
        &self,
        http_contract: &mut HttpContract,
        id: StatementId,
        formulas: &ReadFormulas,
    ) {
        if !self
            .module_set
            .heading(id)
            .comment
            .has_mark(MarkKind::Actor)
        {
            http_contract.faults.push(self.fault_of_element(
                id,
                HttpContractFaultKind::ActionWithoutActor,
                &format!("has no {} saying who does it", MarkKind::Actor.written()),
            ));
            return;
        }
        let actor_kinds: Vec<ActorKind> = self.actor_kinds(id);
        if actor_kinds.is_empty() {
            // None of the actors it names is declared, which is reported already.
            return;
        }
        let element_id: String = self.element_id(id, ElementKind::Action);
        if actor_kinds
            .iter()
            .all(|actor_kind: &ActorKind| *actor_kind == ActorKind::Program)
        {
            http_contract
                .elements_without_route
                .push(ElementWithoutRoute {
                    element_id,
                    reason: ReasonWithoutRoute::DoneByProgramOnly,
                });
            return;
        }
        let changed_ids: Vec<StatementId> = self
            .named_statements
            .variables_changed(id)
            .into_iter()
            .collect();
        let [variable_id] = changed_ids[..] else {
            http_contract.faults.push(self.fault_of_element(
                id,
                HttpContractFaultKind::ActionNotOnOneVariable,
                &self.what_it_changes(&changed_ids),
            ));
            return;
        };
        let Some(held_aggregates) = formulas.aggregates_by_variable.get(&variable_id) else {
            return;
        };
        let variable_name: &str = self.name(variable_id);
        let (method, address): (HttpMethod, String) = match held_aggregates {
            HeldAggregates::One => (HttpMethod::Put, address_of(variable_name)),
            HeldAggregates::Collection => {
                match self.change_of_collection(id, variable_id, formulas) {
                    CollectionChange::ChangesOneMember => {
                        (HttpMethod::Patch, address_of_member(variable_name))
                    }
                    CollectionChange::RemovesOneMember => {
                        (HttpMethod::Delete, address_of_member(variable_name))
                    }
                    CollectionChange::Other => (HttpMethod::Post, address_of(variable_name)),
                }
            }
        };
        http_contract.routes.push(HttpRoute {
            method,
            address,
            query: None,
            element_id,
            joined_element_ids: vec![],
        });
    }

    fn change_of_collection(
        &self,
        action_id: StatementId,
        collection_id: StatementId,
        formulas: &ReadFormulas,
    ) -> CollectionChange {
        ChangeReader {
            module_set: self.module_set,
            named_statements: self.named_statements,
            bodies: &formulas.bodies,
            collection_id,
        }
        .change_by(action_id)
    }

    /// What is wrong with an action that has no address, after its name.
    fn what_it_changes(&self, changed_ids: &[StatementId]) -> String {
        let changed: String = if changed_ids.is_empty() {
            "no variable".to_string()
        } else {
            let names: Vec<&str> = changed_ids
                .iter()
                .map(|id: &StatementId| self.name(*id))
                .collect();
            format!("{} variables ({})", names.len(), names.join(", "))
        };
        format!("changes {changed}: an action of a person or a service has an address when it changes one")
    }

    /// The kinds of the declared actors that do an action.
    fn actor_kinds(&self, action_id: StatementId) -> Vec<ActorKind> {
        let actor_names: Vec<String> = actors_of(
            self.module_set.heading(action_id).comment,
            self.declared_actors,
        );
        self.declared_actors
            .actors
            .iter()
            .filter(|actor: &&Actor| actor_names.contains(&actor.name))
            .map(|actor: &Actor| actor.kind)
            .collect()
    }

    fn name(&self, id: StatementId) -> &str {
        self.module_set.heading(id).name
    }

    fn is_served(&self, id: StatementId) -> bool {
        self.module_set
            .heading(id)
            .comment
            .has_mark(MarkKind::Served)
    }

    /// Whether a declared person or service reads it: a route without one would lead nobody anywhere.
    fn has_reader(&self, id: StatementId) -> bool {
        !self.reader_names(id).is_empty()
    }

    /// The declared persons and services that read it.
    fn reader_names(&self, id: StatementId) -> Vec<String> {
        readers_of(self.module_set.heading(id).comment, self.declared_actors)
    }

    /// The id of its node in the graph.
    fn element_id(&self, id: StatementId, kind: ElementKind) -> String {
        element_id(kind, self.module_set.module_of(id).name, self.name(id))
    }

    /// A fault where an element stands; `what_is_wrong` goes on after its name.
    fn fault_of_element(
        &self,
        id: StatementId,
        kind: HttpContractFaultKind,
        what_is_wrong: &str,
    ) -> HttpContractFault {
        let heading: Heading = self.module_set.heading(id);
        HttpContractFault {
            kind,
            text: format!("{} {what_is_wrong}", heading.name),
            place: TlaPlace {
                file: self.module_set.module_of(id).path.to_string(),
                line: heading.line,
            },
        }
    }
}
