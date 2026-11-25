use super::*;

const HOST: &str = "play.example:9000";

#[test]
fn a_squad_is_eight_all_school_mages_unless_the_template_says_otherwise() {
    let t = Template::default();
    assert_eq!(t.count, 8);
    let spec = t.create("Blargerton Squad A");
    assert_eq!(spec.template.as_deref(), Some("All-School Mage"));
    assert!(
        ac_client::creation::preset(&t.template).is_some(),
        "one of our builds"
    );
    assert!(ac_client::creation::valid_name(&spec.name));
    let t: Template = serde_json::from_str(r#"{"count": 3, "template": "Life Caster"}"#).unwrap();
    assert_eq!(
        (t.count, t.template.as_str(), t.town.as_str()),
        (3, "Life Caster", "Holtburg")
    );
}

#[test]
fn making_a_squad_gives_each_member_an_account_and_the_escort_its_role() {
    let mut servers = Servers::default();
    let mut entries = vec![Entry {
        host: HOST.into(),
        account: "rawr".into(),
        role: Role::Leader,
        create: None,
    }];
    let t = Template {
        count: 3,
        ..Template::default()
    };
    let made = make(&t, HOST, "rawr", "Blargerton", &mut servers, &mut entries);
    assert_eq!(made, vec!["rawrsquad1", "rawrsquad2", "rawrsquad3"]);
    let logins = servers.accounts_for(HOST);
    assert_eq!(logins.len(), 3);
    assert!(logins.iter().all(|l| l.password.len() == 20));
    assert!(logins.iter().any(|l| l.character == "Blargerton Squad C"));
    let squad: Vec<_> = entries.iter().filter(|e| e.role == Role::Squad).collect();
    assert_eq!(squad.len(), 3);
    assert_eq!(
        entry_of(&entries, HOST, "rawr").map(|e| e.role),
        Some(Role::Escort)
    );
    // Made again, nobody new and no password changed.
    let before: Vec<String> = logins.iter().map(|l| l.password.clone()).collect();
    assert!(make(&t, HOST, "rawr", "Blargerton", &mut servers, &mut entries).is_empty());
    let after: Vec<String> = servers
        .accounts_for(HOST)
        .iter()
        .map(|l| l.password.clone())
        .collect();
    assert_eq!(before, after);
    assert_eq!(entries.len(), 4);
}

#[test]
fn a_squad_of_eight_grows_by_the_ninth_alone() {
    let mut servers = Servers::default();
    let mut entries = Vec::new();
    let mut t = Template::default();
    make(&t, HOST, "rawr", "Blargerton", &mut servers, &mut entries);
    t.count = 9;
    let made = make(&t, HOST, "rawr", "Blargerton", &mut servers, &mut entries);
    assert_eq!(made, ["rawrsquad9"]);
    let ninth = entry_of(&entries, HOST, "rawrsquad9").expect("an entry for the ninth");
    let name = ninth.create.as_ref().map(|c| c.name.as_str());
    assert_eq!(name, Some("Blargerton Squad I"));
    assert_eq!(chain(&t, "rawr", "Blargerton").len(), 9);
}

#[test]
fn the_squad_s_profile_is_put_on_the_shelf_once_and_an_edit_stands() {
    let shelf = ac_client::profile::Library::default();
    let dir = std::env::temp_dir().join(format!("acswarm-squad-shelf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    shelf.open(&dir);
    shelve_profile(&shelf);
    let put = shelf.get(ac_client::profile::SQUAD).expect("shelved");
    assert_eq!(put.rules.len(), 1);
    let mut edited = (*put).clone();
    edited.rules.clear();
    shelf.put(edited).unwrap();
    shelve_profile(&shelf);
    assert!(shelf
        .get(ac_client::profile::SQUAD)
        .unwrap()
        .rules
        .is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_squad_s_chain_runs_from_its_first_member_down() {
    let t = Template {
        count: 3,
        ..Template::default()
    };
    let links = chain(&t, "rawr", "Blargerton");
    let names: Vec<&str> = links.iter().map(|l| l.character.as_str()).collect();
    assert_eq!(
        names,
        [
            "Blargerton Squad A",
            "Blargerton Squad B",
            "Blargerton Squad C"
        ]
    );
    assert_eq!(links[0].account, "rawrsquad1");
}
