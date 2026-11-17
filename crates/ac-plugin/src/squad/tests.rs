use super::*;

const HOST: &str = "play.example:9000";

#[test]
fn a_squad_is_eight_war_mages_unless_the_template_says_otherwise() {
    let t = Template::default();
    assert_eq!(t.count, 8);
    let spec = t.create("Blargerton Squad A");
    assert_eq!(spec.template.as_deref(), Some("War Mage"));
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
fn a_squad_never_outgrows_a_fellowship_with_its_escort() {
    let mut servers = Servers::default();
    let mut entries = Vec::new();
    let t = Template {
        count: 20,
        ..Template::default()
    };
    assert_eq!(
        make(&t, HOST, "rawr", "Blargerton", &mut servers, &mut entries).len(),
        8
    );
}
