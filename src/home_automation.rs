use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};
use std::sync::mpsc::Sender;
use std::time::{Duration};
use serde::{Deserialize, Serialize};
use rust_i18n::t;
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;
#[cfg(not(windows))]
use crate::automation::VIRTUAL_KEY;

use crate::types::AgentEvent;
use crate::fs_util::{read_env_var_from_file, write_env_var_to_file};

/// Types d'objets BACnet standards pour l'environnement hospitalier
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BacnetObjectType {
    AnalogInput = 0,
    AnalogOutput = 1,
    AnalogValue = 2,
    BinaryInput = 3,
    BinaryOutput = 4,
    BinaryValue = 5,
}

impl BacnetObjectType {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "analog_input" | "ai" => Some(Self::AnalogInput),
            "analog_output" | "ao" => Some(Self::AnalogOutput),
            "analog_value" | "av" => Some(Self::AnalogValue),
            "binary_input" | "bi" => Some(Self::BinaryInput),
            "binary_output" | "bo" => Some(Self::BinaryOutput),
            "binary_value" | "bv" => Some(Self::BinaryValue),
            _ => None,
        }
    }
}

/// Valeurs manipulables en écriture BACnet
#[derive(Debug, Clone)]
pub enum BacnetValue {
    Boolean(bool),
    Real(f32),
    Unsigned(u32),
}

/// Client BACnet/IP natif en UDP pour établissements hospitaliers (port standard 47808 / 0xBAC0)
pub struct NativeBacnetClient;

impl NativeBacnetClient {
    pub const DEFAULT_PORT: u16 = 47808;

    /// Construit une trame BVLL / NPDU / APDU pour le service WriteProperty (0x0F)
    pub fn build_write_property_packet(
        object_type: BacnetObjectType,
        instance: u32,
        property_id: u32,
        value: &BacnetValue,
        priority: Option<u8>,
    ) -> Vec<u8> {
        let mut packet = Vec::with_capacity(64);

        // 1. BVLL Header (Type: 0x81 BACnet/IP, Function: 0x0A Original-Unicast-NPDU, Length: 2 bytes)
        packet.push(0x81);
        packet.push(0x0A);
        packet.extend_from_slice(&[0x00, 0x00]); // Sera mis à jour à la fin

        // 2. NPDU (Version: 0x01, Control: 0x04 = Expecting replying APDU)
        packet.push(0x01);
        packet.push(0x04);

        // 3. APDU : Confirmed-Request (0x00), Max segments / Max APDU (0x02, 0x04), Invoke ID (0x01), Service: WriteProperty (0x0F)
        let invoke_id = 0x01;
        packet.extend_from_slice(&[0x00, 0x02, 0x04, invoke_id, 0x0F]);

        // Tag [0] Object Identifier
        let obj_type_num = object_type as u32;
        let object_id = (obj_type_num << 22) | (instance & 0x3F_FFFF);
        packet.push(0x0C); // Context-specific tag 0, length 4
        packet.extend_from_slice(&object_id.to_be_bytes());

        // Tag [1] Property Identifier (ex: 85 = Present_Value)
        packet.push(0x19); // Context-specific tag 1, length 1
        packet.push(property_id as u8);

        // Tag [3] Opening Tag pour Property Value
        packet.push(0x3E);

        match value {
            BacnetValue::Boolean(b) => {
                packet.push(0x11); // Application tag 1 (Boolean), length 1
                packet.push(if *b { 1 } else { 0 });
            }
            BacnetValue::Real(f) => {
                packet.push(0x44); // Application tag 4 (Real), length 4
                packet.extend_from_slice(&f.to_be_bytes());
            }
            BacnetValue::Unsigned(u) => {
                packet.push(0x21); // Application tag 2 (Unsigned), length 1
                packet.push(*u as u8);
            }
        }

        // Closing Tag [3]
        packet.push(0x3F);

        // Tag [4] Priority (1 = Life Safety / Urgence, 2 = Critique, 8 = Manuel défaut)
        if let Some(prio) = priority {
            packet.push(0x49); // Context-specific tag 4, length 1
            packet.push(prio.clamp(1, 16));
        }

        // Mise à jour de la longueur BVLL totale
        let total_len = packet.len() as u16;
        packet[2..4].copy_from_slice(&total_len.to_be_bytes());
        packet
    }

    /// Émet une commande d'écriture BACnet/IP vers un équipement hospitalier
    pub fn send_write_property(
        target_addr_str: &str,
        object_type: BacnetObjectType,
        instance: u32,
        property_id: u32,
        value: BacnetValue,
        priority: Option<u8>,
    ) -> Result<(), String> {
        let clean_addr = target_addr_str.trim();
        let full_addr = if clean_addr.contains(':') {
            clean_addr.to_string()
        } else {
            format!("{clean_addr}:{}", Self::DEFAULT_PORT)
        };

        let target_socket_addr: SocketAddr = full_addr.parse()
            .map_err(|e| format!("Adresse BACnet/IP invalide '{full_addr}' : {e}"))?;

        let packet = Self::build_write_property_packet(object_type, instance, property_id, &value, priority);

        let socket = UdpSocket::bind("0.0.0.0:0")
            .map_err(|e| format!("Erreur socket UDP BACnet : {e}"))?;
        socket.set_broadcast(true).ok();
        socket.send_to(&packet, target_socket_addr)
            .map_err(|e| format!("Échec envoi datagramme BACnet/IP vers {full_addr} : {e}"))?;

        println!("[BACnet/IP Natif] Trame envoyée à {full_addr} : {object_type:?} instance={instance}, prio={priority:?}");
        Ok(())
    }
}

/// Récupère l'adresse du serveur ou automate BACnet/IP configuré
pub fn get_bacnet_gateway_ip() -> String {
    std::env::var("BACNET_GATEWAY_IP")
        .ok()
        .or_else(|| read_env_var_from_file(".env", "BACNET_GATEWAY_IP"))
        .or_else(|| std::env::var("BACNET_SERVER_IP").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "192.168.1.200:47808".to_string())
}

/// Enregistre l'adresse de l'automate BACnet/IP dans la configuration persistante (.env)
pub fn set_bacnet_gateway_ip(gateway: &str) -> std::io::Result<()> {
    let clean = gateway.trim();
    std::env::set_var("BACNET_GATEWAY_IP", clean);
    write_env_var_to_file(".env", "BACNET_GATEWAY_IP", clean)?;
    Ok(())
}

/// Clusters Matter standardisés pour le pilotage direct de la chambre
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatterClusterId {
    OnOff = 0x0006,
    LevelControl = 0x0008,
    WindowCovering = 0x0102,
    Thermostat = 0x0201,
}

/// Contrôleur Matter local opérant sans passerelle cloud
pub struct NativeMatterController;

impl NativeMatterController {
    pub const MATTER_PORT: u16 = 5540;

    /// Résout le cluster Matter à partir d'un libellé normalisé
    pub fn resolve_cluster(domain_or_cluster: &str) -> MatterClusterId {
        match domain_or_cluster.trim().to_lowercase().as_str() {
            "cover" | "window_covering" | "volet" | "store" => MatterClusterId::WindowCovering,
            "level" | "brightness" | "level_control" | "dimmer" => MatterClusterId::LevelControl,
            "climate" | "thermostat" | "hvac" | "temperature" => MatterClusterId::Thermostat,
            _ => MatterClusterId::OnOff,
        }
    }

    /// Émet une commande de cluster Matter en UDP local
    pub fn send_cluster_command(
        device_address: &str,
        cluster: MatterClusterId,
        command_id: u8,
        payload: &[u8],
    ) -> Result<(), String> {
        let clean_addr = device_address.trim();
        let full_addr = if clean_addr.contains(':') {
            clean_addr.to_string()
        } else {
            format!("{clean_addr}:{}", Self::MATTER_PORT)
        };

        let socket_addr: SocketAddr = full_addr.parse()
            .map_err(|e| format!("Adresse Matter invalide '{full_addr}' : {e}"))?;

        // Encodage simplifié du cadre Matter UDP (Header de message non chiffré / CASE local)
        let mut frame = Vec::with_capacity(32 + payload.len());
        frame.extend_from_slice(&[0x00, 0x01]); // Message Flags & Session ID
        frame.extend_from_slice(&(cluster as u32).to_le_bytes());
        frame.push(command_id);
        frame.extend_from_slice(payload);

        let socket = UdpSocket::bind("0.0.0.0:0")
            .map_err(|e| format!("Erreur socket UDP Matter : {e}"))?;
        socket.send_to(&frame, socket_addr)
            .map_err(|e| format!("Échec envoi paquet Matter local vers {full_addr} : {e}"))?;

        println!("[Matter Natif] Commande 0x{command_id:02X} cluster {cluster:?} transmise à {full_addr}");
        Ok(())
    }
}

/// Récupère l'adresse IP du nœud Matter configuré par défaut
pub fn get_matter_device_ip() -> String {
    std::env::var("MATTER_DEVICE_IP")
        .ok()
        .or_else(|| read_env_var_from_file(".env", "MATTER_DEVICE_IP"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "192.168.1.150:5540".to_string())
}

/// Enregistre l'adresse du nœud Matter dans la configuration persistante (.env)
pub fn set_matter_device_ip(device_ip: &str) -> std::io::Result<()> {
    let clean = device_ip.trim();
    std::env::set_var("MATTER_DEVICE_IP", clean);
    write_env_var_to_file(".env", "MATTER_DEVICE_IP", clean)?;
    Ok(())
}

/// Récupère les alias d'actionneurs BACnet configurés (nom, type_objet, instance, priorité)
pub fn get_bacnet_aliases() -> Vec<(String, String, u32, u8)> {
    if let Ok(json_str) = std::env::var("BACNET_ALIASES").or_else(|_| read_env_var_from_file(".env", "BACNET_ALIASES").ok_or(())) {
        if let Ok(list) = serde_json::from_str::<Vec<(String, String, u32, u8)>>(&json_str) {
            return list;
        }
    }
    vec![
        ("appel_soignant".to_string(), "binary_output".to_string(), 1, 1),
        ("climatisation".to_string(), "analog_value".to_string(), 2, 8),
        ("lumiere_chambre".to_string(), "analog_value".to_string(), 3, 8),
        ("lit_hauteur".to_string(), "analog_value".to_string(), 4, 8),
    ]
}

/// Enregistre les alias d'actionneurs BACnet dans `.env`
pub fn save_bacnet_aliases(aliases: &[(String, String, u32, u8)]) -> std::io::Result<()> {
    let json = serde_json::to_string(aliases).unwrap_or_default();
    std::env::set_var("BACNET_ALIASES", &json);
    write_env_var_to_file(".env", "BACNET_ALIASES", &json)
}

/// Récupère les alias d'actionneurs Matter configurés (nom, domaine)
pub fn get_matter_aliases() -> Vec<(String, String)> {
    if let Ok(json_str) = std::env::var("MATTER_ALIASES").or_else(|_| read_env_var_from_file(".env", "MATTER_ALIASES").ok_or(())) {
        if let Ok(list) = serde_json::from_str::<Vec<(String, String)>>(&json_str) {
            return list;
        }
    }
    vec![
        ("volet_chambre".to_string(), "cover".to_string()),
        ("lumiere_lit".to_string(), "light".to_string()),
        ("prise_respirateur".to_string(), "switch".to_string()),
    ]
}

/// Enregistre les alias d'actionneurs Matter dans `.env`
pub fn save_matter_aliases(aliases: &[(String, String)]) -> std::io::Result<()> {
    let json = serde_json::to_string(aliases).unwrap_or_default();
    std::env::set_var("MATTER_ALIASES", &json);
    write_env_var_to_file(".env", "MATTER_ALIASES", &json)
}

/// Exécute la procédure médicale d'urgence hospitalière
pub fn execute_hospital_emergency_scene() -> String {
    println!("[Urgence Médicale] 🚨 Déclenchement du protocole d'urgence hospitalière...");
    let mut report = Vec::new();

    // 1. Déclenchement prioritaire de l'appel malade BACnet (Priorité 1 = Life Safety)
    let bacnet_gw = get_bacnet_gateway_ip();
    let nurse_instance = std::env::var("BACNET_NURSE_CALL_INSTANCE")
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(1);

    match NativeBacnetClient::send_write_property(
        &bacnet_gw,
        BacnetObjectType::BinaryOutput,
        nurse_instance,
        85, // Present_Value
        BacnetValue::Boolean(true),
        Some(1), // Priorité absolue 1 (Life Safety)
    ) {
        Ok(()) => report.push("Appel soignant BACnet déclenché (Priorité 1 - Life Safety).".to_string()),
        Err(e) => eprintln!("[Urgence BACnet] Erreur émission appel malade : {e}"),
    }

    // 2. Émission d'un télégramme KNX d'urgence infirmière
    let knx_nurse_addr = resolve_knx_alias("appel_infirmiere");
    let knx_target = if knx_nurse_addr == "appel_infirmiere" { "1/0/1" } else { &knx_nurse_addr };
    if let Err(e) = send_knx_direct_udp(knx_target, 1) {
        eprintln!("[Urgence KNX] Erreur émission télégramme appel malade : {e}");
    } else {
        report.push(format!("Télégramme KNX d'urgence infirmière envoyé sur {knx_target}."));
    }

    // 3. Allumage complet des éclairages de la chambre hospitalière
    let light_instance = std::env::var("BACNET_LIGHT_INSTANCE")
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(2);
    let _ = NativeBacnetClient::send_write_property(
        &bacnet_gw,
        BacnetObjectType::AnalogValue,
        light_instance,
        85,
        BacnetValue::Real(100.0),
        Some(2),
    );

    let knx_light_addr = resolve_knx_alias("lumieres");
    let knx_light_target = if knx_light_addr == "lumieres" { "1/1/1" } else { &knx_light_addr };
    let _ = send_knx_direct_udp(knx_light_target, 1);

    // 4. Ouverture intégrale des volets et stores (Matter Cluster 0x0102 Window Covering, Command 0x00 Open)
    let matter_ip = get_matter_device_ip();
    let _ = NativeMatterController::send_cluster_command(
        &matter_ip,
        MatterClusterId::WindowCovering,
        0x00, // Open
        &[],
    );

    let knx_cover_addr = resolve_knx_alias("volets");
    let knx_cover_target = if knx_cover_addr == "volets" { "2/1/1" } else { &knx_cover_target_fallback(&knx_cover_addr) };
    let _ = send_knx_direct_udp(knx_cover_target, 0); // 0 = Montée / Ouverture en DPT 1.008
    report.push("Volets et éclairages ouverts au maximum pour faciliter l'accès soignant.".to_string());

    // 5. Maintien de l'audio en alerte sonore locale
    crate::play_earcon(crate::Earcon::Error);

    if report.is_empty() {
        "🚨 Protocole d'urgence médicale activé : alerte soignants transmise, éclairages allumés et volets ouverts.".to_string()
    } else {
        format!("🚨 Protocole d'urgence médicale activé : {}", report.join(" "))
    }
}

fn knx_cover_target_fallback(alias: &str) -> String {
    if alias.contains('/') { alias.to_string() } else { "2/1/1".to_string() }
}

/// Entité Home Assistant résumée
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HaEntitySummary {
    pub entity_id: String,
    pub state: String,
    pub friendly_name: Option<String>,
}

static INSTALLED_ENTITIES_CACHE: Mutex<Option<(std::time::Instant, Vec<HaEntitySummary>)>> = Mutex::new(None);

/// Récupère et met en cache l'ensemble des entités domotiques installées sur le serveur Home Assistant
pub fn get_installed_entities() -> Vec<HaEntitySummary> {
    const CACHE_TTL: Duration = Duration::from_secs(60);
    if let Ok(guard) = INSTALLED_ENTITIES_CACHE.lock() {
        if let Some((time, ref list)) = *guard {
            if time.elapsed() < CACHE_TTL && !list.is_empty() {
                return list.clone();
            }
        }
    }

    let token = get_home_assistant_token();
    if token.is_empty() {
        return Vec::new();
    }

    let base_url = get_home_assistant_url();
    let endpoint = format!("{base_url}/api/states");

    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(1500))
        .build()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let states_val: serde_json::Value = match rt.block_on(async {
        let resp = client.get(&endpoint).bearer_auth(token.trim()).send().await.ok()?;
        if resp.status().is_success() {
            resp.json::<serde_json::Value>().await.ok()
        } else {
            None
        }
    }) {
        Some(v) => v,
        None => return Vec::new(),
    };

    let mut entities = Vec::new();
    if let Some(arr) = states_val.as_array() {
        for item in arr {
            let entity_id = item.get("entity_id").and_then(|v| v.as_str()).unwrap_or("");
            let domain = entity_id.split('.').next().unwrap_or("");
            let is_controllable_domain = matches!(
                domain,
                "light" | "switch" | "cover" | "climate" | "fan" | "button" | "scene" | "lock"
            );
            if is_controllable_domain {
                let state = item.get("state").and_then(|v| v.as_str()).unwrap_or("unknown").to_string();
                let friendly_name = item.pointer("/attributes/friendly_name")
                    .and_then(|v| v.as_str())
                    .map(String::from);
                entities.push(HaEntitySummary {
                    entity_id: entity_id.to_string(),
                    state,
                    friendly_name,
                });
            }
        }
    }

    if let Ok(mut guard) = INSTALLED_ENTITIES_CACHE.lock() {
        *guard = Some((std::time::Instant::now(), entities.clone()));
    }

    entities
}

/// Formate la liste des équipements installés pour injection directe dans le prompt LLM
pub fn get_installed_entities_prompt_context() -> String {
    let mut sections = Vec::new();

    // 1. Équipements de chambre hospitalière déclarés (BACnet, Matter, KNX)
    let bacnet_list = get_bacnet_aliases();
    let matter_list = get_matter_aliases();
    let knx_list = get_knx_aliases();

    let mut hospital_lines = Vec::new();
    for (name, obj_type, instance, prio) in bacnet_list {
        hospital_lines.push(format!(
            "- \"{name}\" -> protocole: \"bacnet\", entity_id: \"{name}\", data: {{\"object_type\": \"{obj_type}\", \"instance\": {instance}, \"priority\": {prio}}}"
        ));
    }
    for (name, domain) in matter_list {
        hospital_lines.push(format!(
            "- \"{name}\" -> protocole: \"matter\", domain: \"{domain}\", entity_id: \"{name}\""
        ));
    }
    for (name, addr) in knx_list {
        hospital_lines.push(format!(
            "- \"{name}\" -> protocole: \"knx\", domain: \"knx\", address: \"{addr}\""
        ));
    }

    if !hospital_lines.is_empty() {
        sections.push(format!(
            "\n[Équipements de chambre hospitalière natifs (BACnet, Matter, KNX)] :\n{}\n",
            hospital_lines.join("\n")
        ));
    }

    // 2. Équipements Home Assistant (si serveur connecté)
    let entities = get_installed_entities();
    if !entities.is_empty() {
        let lines: Vec<String> = entities.iter().take(30).map(|e| {
            let name = e.friendly_name.as_deref().unwrap_or(&e.entity_id);
            format!("- \"{}\" -> entity_id: \"{}\" (état actuel: {})", name, e.entity_id, e.state)
        }).collect();
        sections.push(format!("[Appareils domotiques Home Assistant détectés] :\n{}\n", lines.join("\n")));
    }

    sections.join("\n")
}
/// Récupère l'URL configurée de Home Assistant (ex: http://homeassistant.local:8123)
pub fn get_home_assistant_url() -> String {
    std::env::var("HASS_URL")
        .ok()
        .or_else(|| read_env_var_from_file(".env", "HASS_URL"))
        .or_else(|| std::env::var("HOME_ASSISTANT_URL").ok())
        .or_else(|| read_env_var_from_file(".env", "HOME_ASSISTANT_URL"))
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://homeassistant.local:8123".to_string())
}

/// Récupère le jeton d'accès longue durée (Long-Lived Access Token) Home Assistant
pub fn get_home_assistant_token() -> String {
    crate::fs_util::get_secret("HASS_TOKEN")
        .or_else(|| crate::fs_util::get_secret("HOME_ASSISTANT_TOKEN"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Enregistre l'URL et le jeton Home Assistant dans le fichier `.env`
pub fn set_home_assistant_config(url: &str, token: &str) -> std::io::Result<()> {
    let clean_url = url.trim().trim_end_matches('/');
    let clean_token = token.trim();
    std::env::set_var("HASS_URL", clean_url);
    write_env_var_to_file(".env", "HASS_URL", clean_url)?;
    if let Err(e) = crate::fs_util::set_secret("HASS_TOKEN", clean_token) {
        eprintln!("[Home Automation] Erreur sauvegarde token dans le trousseau: {e}");
    }
    Ok(())
}


/// Récupère la liste des alias / fonctions nommées KNX configurées (nom => adresse X/Y/Z)
pub fn get_knx_aliases() -> Vec<(String, String)> {
    if let Ok(aliases_json) = std::env::var("KNX_ALIASES").or_else(|_| read_env_var_from_file(".env", "KNX_ALIASES").ok_or(())) {
        if let Ok(map) = serde_json::from_str::<std::collections::BTreeMap<String, String>>(&aliases_json) {
            return map.into_iter().collect();
        }
        if let Ok(list) = serde_json::from_str::<Vec<(String, String)>>(&aliases_json) {
            return list;
        }
    }
    vec![
        ("lumiere_salon".to_string(), "1/1/1".to_string()),
        ("volet_chambre".to_string(), "2/1/1".to_string()),
        ("lit_plat".to_string(), "3/1/0".to_string()),
        ("lit_tete".to_string(), "3/1/1".to_string()),
    ]
}

/// Enregistre les alias KNX dans la configuration persistante (.env)
pub fn save_knx_aliases(aliases: &[(String, String)]) -> std::io::Result<()> {
    let map: std::collections::BTreeMap<String, String> = aliases.iter().cloned().collect();
    let json = serde_json::to_string(&map).unwrap_or_default();
    std::env::set_var("KNX_ALIASES", &json);
    write_env_var_to_file(".env", "KNX_ALIASES", &json)
}


/// Récupère l'adresse de la passerelle ou routeur KNX/IP (ex: 224.0.23.12:3671 ou 192.168.1.120:3671)
pub fn get_knx_gateway_ip() -> String {
    std::env::var("KNX_GATEWAY_IP")
        .ok()
        .or_else(|| read_env_var_from_file(".env", "KNX_GATEWAY_IP"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "224.0.23.12:3671".to_string())
}

/// Enregistre l'adresse de la passerelle KNX/IP dans `.env`
pub fn set_knx_gateway_ip(gateway: &str) -> std::io::Result<()> {
    let clean = gateway.trim();
    std::env::set_var("KNX_GATEWAY_IP", clean);
    write_env_var_to_file(".env", "KNX_GATEWAY_IP", clean)?;
    Ok(())
}

/// Parse une adresse de groupe KNX ("1/2/3" en 3 niveaux ou "1/200" en 2 niveaux) en entier 16-bit
pub fn parse_knx_group_address(addr_str: &str) -> Option<u16> {
    let clean = addr_str.trim();
    if clean.contains('/') {
        let parts: Vec<&str> = clean.split('/').collect();
        if parts.len() == 3 {
            let main = parts[0].trim().parse::<u16>().ok()?;
            let middle = parts[1].trim().parse::<u16>().ok()?;
            let sub = parts[2].trim().parse::<u16>().ok()?;
            if main <= 31 && middle <= 7 && sub <= 255 {
                return Some(((main & 0x1F) << 11) | ((middle & 0x07) << 8) | (sub & 0xFF));
            }
        } else if parts.len() == 2 {
            let main = parts[0].trim().parse::<u16>().ok()?;
            let sub = parts[1].trim().parse::<u16>().ok()?;
            if main <= 31 && sub <= 2047 {
                return Some(((main & 0x1F) << 11) | (sub & 0x07FF));
            }
        }
    } else if let Ok(val) = clean.parse::<u16>() {
        return Some(val);
    }
    None
}


static KNX_STATE_CACHE: Mutex<Option<std::collections::HashMap<String, bool>>> = Mutex::new(None);

/// Initialise ou met à jour l'état mémorisé (ON/OFF) d'une fonction ou adresse KNX
pub fn set_knx_state(alias_or_addr: &str, is_on: bool) {
    let mut guard = KNX_STATE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(std::collections::HashMap::new);
    let norm = alias_or_addr.trim().to_lowercase().replace([' ', '-'], "_");
    map.insert(norm.clone(), is_on);
    map.insert(alias_or_addr.trim().to_string(), is_on);
}

/// Récupère l'état actuel en cache (ON/OFF) d'une fonction ou adresse KNX
pub fn get_knx_state(alias_or_addr: &str) -> Option<bool> {
    let guard = KNX_STATE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.as_ref()?;
    let norm = alias_or_addr.trim().to_lowercase().replace([' ', '-'], "_");
    map.get(&norm).copied().or_else(|| map.get(alias_or_addr.trim()).copied())
}

/// Interroge l'état d'une fonction KNX auprès de Home Assistant ou du cache local
pub fn fetch_knx_state_from_ha_or_cache(alias: &str, addr: &str) -> Option<bool> {
    // 1. Consultation immédiate du cache local
    if let Some(cached) = get_knx_state(alias).or_else(|| get_knx_state(addr)) {
        return Some(cached);
    }

    // 2. Si Home Assistant est configuré, interroger son API REST
    let token = get_home_assistant_token();
    if !token.is_empty() {
        let base_url = get_home_assistant_url();
        let norm_alias = alias.trim().to_lowercase().replace([' ', '-'], "_");
        // Tester les identifiants d'entités plausibles
        let candidate_entities = [
            format!("light.{norm_alias}"),
            format!("switch.{norm_alias}"),
            format!("cover.{norm_alias}"),
            format!("binary_sensor.{norm_alias}"),
        ];

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(600))
            .build()
            .ok()?;

        for entity in &candidate_entities {
            let endpoint = format!("{base_url}/api/states/{entity}");
            let state_str = rt.block_on(async {
                let resp = client.get(&endpoint).bearer_auth(token.trim()).send().await.ok()?;
                if resp.status().is_success() {
                    let val = resp.json::<serde_json::Value>().await.ok()?;
                    val.get("state").and_then(|s| s.as_str()).map(|s| s.to_string())
                } else {
                    None
                }
            });

            if let Some(st) = state_str {
                let is_on = match st.to_lowercase().as_str() {
                    "on" | "open" | "1" | "true" => true,
                    "off" | "closed" | "close" | "0" | "false" => false,
                    _ => false,
                };
                set_knx_state(alias, is_on);
                set_knx_state(addr, is_on);
                return Some(is_on);
            }
        }
    }
    None
}


/// Construit un télégramme de lecture KNXnet/IP ROUTING_INDICATION (GroupValue_Read)
pub fn build_knx_routing_read_indication(group_addr: u16) -> [u8; 17] {
    let dest_hi = (group_addr >> 8) as u8;
    let dest_lo = (group_addr & 0xFF) as u8;

    [
        0x06,       // Header length
        0x10,       // Version 1.0
        0x05, 0x30, // Service Type: ROUTING_INDICATION (0x0530)
        0x00, 0x11, // Total length (17 octets)
        0x29,       // Message Code: L_Data.ind
        0x00,       // Additional Info Length
        0xBC,       // Control 1: standard frame, normal priority
        0xE0,       // Control 2: group address target, hop count = 6
        0x00, 0x00, // Source address: 0.0.0
        dest_hi, dest_lo, // Destination group address
        0x01,       // Data length (1 octet)
        0x00,       // TPCI
        0x00,       // APCI A_GroupValue_Read (0x00)
    ]
}
/// Résout un alias KNX (ex: "lumiere_salon", "lit_medicalise") vers une adresse de groupe réelle ("1/2/3")
/// en consultant les configurations déclarées dans le `.env` (`KNX_ALIASES` ou `KNX_ADDR_*`).
pub fn resolve_knx_alias(alias_or_addr: &str) -> String {
    let clean = alias_or_addr.trim();
    // Si c'est déjà une adresse de groupe valide ("1/2/3"), la conserver telle quelle
    if parse_knx_group_address(clean).is_some() {
        return clean.to_string();
    }

    let norm_key = clean.to_lowercase().replace([' ', '-'], "_");

    // 1. Recherche dans les alias KNX configurés
    for (k, v) in get_knx_aliases() {
        if k.to_lowercase().replace([' ', '-'], "_") == norm_key {
            return v;
        }
    }

    // 2. Recherche par variable dédiée KNX_ADDR_* ou KNX_ALIAS_* (ex: KNX_ADDR_LUMIERE_SALON="1/2/3")
    let env_key = format!("KNX_ADDR_{}", norm_key.to_uppercase());
    if let Ok(val) = std::env::var(&env_key).or_else(|_| read_env_var_from_file(".env", &env_key).ok_or(())) {
        let v = val.trim().to_string();
        if !v.is_empty() { return v; }
    }
    let env_alias_key = format!("KNX_ALIAS_{}", norm_key.to_uppercase());
    if let Ok(val) = std::env::var(&env_alias_key).or_else(|_| read_env_var_from_file(".env", &env_alias_key).ok_or(())) {
        let v = val.trim().to_string();
        if !v.is_empty() { return v; }
    }

    clean.to_string()
}

/// Construit un datagramme KNXnet/IP ROUTING_INDICATION (17 octets, cEMI L_Data.ind, DPT 1.001)
pub fn build_knx_routing_indication(group_addr: u16, value: u8) -> [u8; 17] {
    let dest_hi = (group_addr >> 8) as u8;
    let dest_lo = (group_addr & 0xFF) as u8;
    let apci_data = 0x80 | (value & 0x3F);

    [
        0x06,       // Header length
        0x10,       // Version 1.0
        0x05, 0x30, // Service Type: ROUTING_INDICATION (0x0530)
        0x00, 0x11, // Total length (17 octets)
        0x29,       // Message Code: L_Data.ind
        0x00,       // Additional Info Length
        0xBC,       // Control 1: standard frame, normal priority
        0xE0,       // Control 2: group address target, hop count = 6
        0x00, 0x00, // Source address: 0.0.0
        dest_hi, dest_lo, // Destination group address
        0x01,       // Data length (1 octet)
        0x00,       // TPCI (unsequenced)
        apci_data,  // APCI A_GroupValue_Write
    ]
}

/// Envoi direct d'un télégramme KNXnet/IP UDP sur le réseau local (Multicast standard ou IP dédiée)
pub fn send_knx_direct_udp(group_addr: &str, value: u8) -> Result<(), String> {
    let addr_u16 = parse_knx_group_address(group_addr)
        .ok_or_else(|| t!("home_automation.knx_err_invalid_addr").to_string())?;

    let telegram = build_knx_routing_indication(addr_u16, value);
    let target_dest = get_knx_gateway_ip();
    let target_addr = if target_dest.contains(':') {
        target_dest
    } else {
        format!("{target_dest}:3671")
    };

    let socket = UdpSocket::bind("0.0.0.0:0")
        .map_err(|e| format!("{}: {e}", t!("home_automation.knx_socket_err")))?;
    socket.set_multicast_loop_v4(true).ok();
    socket.set_multicast_ttl_v4(4).ok();

    socket.send_to(&telegram, &target_addr)
        .map_err(|e| format!("{}: {e}", t!("home_automation.knx_send_err")))?;
    set_knx_state(group_addr, value != 0);
    Ok(())
}

/// Informations de connexion extraites d'une URL Home Assistant
#[derive(Debug, Clone)]
pub struct HaConnectionInfo {
    pub is_tls: bool,
    pub host: String,
    pub port: u16,
}

/// Extrait le couple (hôte, port, tls) à partir d'une URL HTTP, HTTPS, WS ou WSS
pub fn parse_ha_connection_info(url_str: &str) -> HaConnectionInfo {
    let clean = url_str.trim();
    let is_tls = clean.starts_with("https://") || clean.starts_with("wss://");
    let default_port = if is_tls { 443 } else { 8123 };

    let without_scheme = url_str
        .strip_prefix("http://")
        .or_else(|| url_str.strip_prefix("ws://"))
        .or_else(|| url_str.strip_prefix("https://"))
        .or_else(|| url_str.strip_prefix("wss://"))
        .unwrap_or(url_str);

    let host_and_port = without_scheme.split('/').next().unwrap_or(without_scheme);
    if let Some((host, port_str)) = host_and_port.split_once(':') {
        let port = port_str.parse::<u16>().unwrap_or(default_port);
        HaConnectionInfo { is_tls, host: host.to_string(), port }
    } else {
        HaConnectionInfo { is_tls, host: host_and_port.to_string(), port: default_port }
    }
}

/// Type abstrait de flux WebSocket (en clair ou chiffré TLS)
pub enum WsStream {
    Plain(TcpStream),
    #[cfg(feature = "native-tls")]
    Tls(native_tls::TlsStream<TcpStream>),
}

impl Read for WsStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            WsStream::Plain(s) => s.read(buf),
            #[cfg(feature = "native-tls")]
            WsStream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for WsStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            WsStream::Plain(s) => s.write(buf),
            #[cfg(feature = "native-tls")]
            WsStream::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            WsStream::Plain(s) => s.flush(),
            #[cfg(feature = "native-tls")]
            WsStream::Tls(s) => s.flush(),
        }
    }
}

impl WsStream {
    pub fn set_read_timeout(&self, dur: Option<Duration>) -> std::io::Result<()> {
        match self {
            WsStream::Plain(s) => s.set_read_timeout(dur),
            #[cfg(feature = "native-tls")]
            WsStream::Tls(s) => s.get_ref().set_read_timeout(dur),
        }
    }

    pub fn set_write_timeout(&self, dur: Option<Duration>) -> std::io::Result<()> {
        match self {
            WsStream::Plain(s) => s.set_write_timeout(dur),
            #[cfg(feature = "native-tls")]
            WsStream::Tls(s) => s.get_ref().set_write_timeout(dur),
        }
    }
}

/// Établit la connexion TCP/TLS et finalise le handshake WebSocket
fn connect_ws_stream(info: &HaConnectionInfo) -> Result<WsStream, String> {
    let tcp = TcpStream::connect((info.host.as_str(), info.port))
        .map_err(|e| format!("Connexion impossible vers {}:{} : {e}", info.host, info.port))?;
    tcp.set_read_timeout(Some(Duration::from_millis(3500))).map_err(|e| e.to_string())?;
    tcp.set_write_timeout(Some(Duration::from_millis(3500))).map_err(|e| e.to_string())?;

    if info.is_tls {
        #[cfg(feature = "native-tls")]
        {
            let connector = native_tls::TlsConnector::builder()
                .danger_accept_invalid_certs(false)
                .build()
                .map_err(|e| format!("Erreur initialisation TLS: {e}"))?;
            let tls_stream = connector.connect(&info.host, tcp)
                .map_err(|e| format!("Échec négociation TLS vers {}: {e}", info.host))?;
            return Ok(WsStream::Tls(tls_stream));
        }
        #[cfg(not(feature = "native-tls"))]
        {
            return Err(format!(
                "L'URL spécifie un chiffrement TLS (wss://{}) mais la fonctionnalité native-tls n'est pas activée.",
                info.host
            ));
        }
    }

    Ok(WsStream::Plain(tcp))
}

/// Envoie une trame WebSocket masquée côté client (RFC 6455)
fn send_ws_masked_text_frame<W: Write>(stream: &mut W, text: &str) -> std::io::Result<()> {
    let payload = text.as_bytes();
    let len = payload.len();
    let mut header = Vec::with_capacity(10);

    // Fin = 1, Opcode = 1 (Text)
    header.push(0x81);

    // Masque client obligatoire = 1 (0x80)
    if len <= 125 {
        header.push(0x80 | (len as u8));
    } else if len <= 65535 {
        header.push(0x80 | 126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(0x80 | 127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }

    // Clé de masquage 4 octets
    let mask_key: [u8; 4] = [0x4C, 0x49, 0x42, 0x54]; // 'LIBT'
    header.extend_from_slice(&mask_key);

    let mut masked_payload = Vec::with_capacity(len);
    for (i, &b) in payload.iter().enumerate() {
        masked_payload.push(b ^ mask_key[i % 4]);
    }

    stream.write_all(&header)?;
    stream.write_all(&masked_payload)?;
    stream.flush()?;
    Ok(())
}

/// Lit une trame texte WebSocket depuis le serveur Home Assistant
fn read_ws_frame<R: Read>(stream: &mut R) -> std::io::Result<String> {
    let mut hdr = [0u8; 2];
    stream.read_exact(&mut hdr)?;

    let payload_len_raw = hdr[1] & 0x7F;
    let payload_len: usize = if payload_len_raw <= 125 {
        payload_len_raw as usize
    } else if payload_len_raw == 126 {
        let mut ext = [0u8; 2];
        stream.read_exact(&mut ext)?;
        u16::from_be_bytes(ext) as usize
    } else {
        let mut ext = [0u8; 8];
        stream.read_exact(&mut ext)?;
        u64::from_be_bytes(ext) as usize
    };

    let is_masked = (hdr[1] & 0x80) != 0;
    let mask_key = if is_masked {
        let mut m = [0u8; 4];
        stream.read_exact(&mut m)?;
        Some(m)
    } else {
        None
    };

    let mut payload = vec![0u8; payload_len];
    stream.read_exact(&mut payload)?;

    if let Some(mask) = mask_key {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
    }

    String::from_utf8(payload).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Exécute un appel de service via le protocole WebSocket natif Home Assistant (`/api/websocket`)
pub fn call_home_assistant_websocket(
    domain: &str,
    service: &str,
    entity_id: Option<&str>,
    data: Option<&serde_json::Value>,
) -> Result<String, String> {
    let token = get_home_assistant_token();
    if token.is_empty() {
        return Err(t!("home_automation.token_missing").to_string());
    }

    let base_url = get_home_assistant_url();
    let conn_info = parse_ha_connection_info(&base_url);

    let mut stream = connect_ws_stream(&conn_info)?;
    stream.set_read_timeout(Some(Duration::from_millis(2500))).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(Duration::from_millis(2500))).map_err(|e| e.to_string())?;

    // 1. Handshake HTTP Upgrade vers WebSocket
    let handshake_req = format!(
        "GET /api/websocket HTTP/1.1\r\n\
         Host: {}:{}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n",
        conn_info.host, conn_info.port
    );
    stream.write_all(handshake_req.as_bytes()).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    // Lecture de la réponse de handshake HTTP 101 Switching Protocols
    let mut response_buf = [0u8; 1024];
    let bytes_read = stream.read(&mut response_buf).map_err(|e| e.to_string())?;
    let resp_str = String::from_utf8_lossy(&response_buf[..bytes_read]);
    if !resp_str.contains("101") && !resp_str.to_lowercase().contains("switching protocols") {
        return Err(format!("Échec du handshake WebSocket Home Assistant: {}", resp_str.lines().next().unwrap_or("")));
    }

    // 2. Réception du message auth_required
    let auth_req_msg = read_ws_frame(&mut stream).map_err(|e| format!("Lecture auth_required: {e}"))?;
    let v: serde_json::Value = serde_json::from_str(&auth_req_msg).unwrap_or_default();
    if v.get("type").and_then(|t| t.as_str()) != Some("auth_required") {
        return Err(format!("Message inattendu au démarrage WebSocket : {auth_req_msg}"));
    }

    // 3. Envoi du jeton d'authentification
    let auth_payload = serde_json::json!({
        "type": "auth",
        "access_token": token
    }).to_string();
    send_ws_masked_text_frame(&mut stream, &auth_payload).map_err(|e| format!("Envoi auth: {e}"))?;

    // 4. Validation auth_ok
    let auth_res_msg = read_ws_frame(&mut stream).map_err(|e| format!("Lecture auth_ok: {e}"))?;
    let auth_res: serde_json::Value = serde_json::from_str(&auth_res_msg).unwrap_or_default();
    if auth_res.get("type").and_then(|t| t.as_str()) != Some("auth_ok") {
        let err_reason = auth_res.get("message").and_then(|m| m.as_str()).unwrap_or(&auth_res_msg);
        return Err(format!("Authentification Home Assistant rejetée : {err_reason}"));
    }

    // 5. Envoi de l'ordre de service domotique
    let mut service_call = serde_json::json!({
        "id": 1,
        "type": "call_service",
        "domain": domain,
        "service": service,
    });

    if let Some(ent) = entity_id {
        service_call["target"] = serde_json::json!({ "entity_id": ent });
        service_call["service_data"] = serde_json::json!({ "entity_id": ent });
    }
    if let Some(extra_data) = data {
        if let Some(obj) = extra_data.as_object() {
            if let Some(sd) = service_call.get_mut("service_data").and_then(|d| d.as_object_mut()) {
                for (k, val) in obj {
                    sd.insert(k.clone(), val.clone());
                }
            } else {
                service_call["service_data"] = extra_data.clone();
            }
        }
    }

    send_ws_masked_text_frame(&mut stream, &service_call.to_string())
        .map_err(|e| format!("Envoi call_service: {e}"))?;

    // 6. Lecture du résultat
    let result_msg = read_ws_frame(&mut stream).map_err(|e| format!("Lecture résultat service: {e}"))?;
    let res_val: serde_json::Value = serde_json::from_str(&result_msg).unwrap_or_default();

    if res_val.get("success").and_then(|s| s.as_bool()).unwrap_or(false) {
        let all_str = t!("home_automation.all_entities").to_string();
        let ent_desc = entity_id.unwrap_or(&all_str);
        let domain_clean = domain;
        Ok(t!("home_automation.action_sent_ws", domain = domain_clean, service = service, entity = ent_desc).to_string())
    } else {
        let err_msg = res_val.pointer("/error/message").and_then(|m| m.as_str()).unwrap_or(&result_msg);
        Err(format!("Erreur Home Assistant : {err_msg}"))
    }
}

static HA_EVENT_LISTENER_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Démarre en tâche de fond l'écoute temps réel des événements et alertes Home Assistant (chutes, capteurs, alarmes)
pub fn start_home_assistant_event_listener(event_tx: Sender<AgentEvent>) {
    if HA_EVENT_LISTENER_ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }

    std::thread::Builder::new()
        .name("ha_event_listener".to_string())
        .spawn(move || {
            let mut backoff_secs = 2;
            loop {
                let token = get_home_assistant_token();
                let base_url = get_home_assistant_url();
                if token.is_empty() || base_url.is_empty() {
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                }

                let conn_info = parse_ha_connection_info(&base_url);
                match run_event_listener_loop(&conn_info, &token, &event_tx) {
                    Ok(()) => {
                        backoff_secs = 2;
                    }
                    Err(err) => {
                        eprintln!("[HA Listener] Déconnexion / Erreur : {err}. Nouvelle tentative dans {backoff_secs}s...");
                        std::thread::sleep(Duration::from_secs(backoff_secs));
                        backoff_secs = (backoff_secs * 2).min(30);
                    }
                }
            }
        })
        .ok();
}

/// Boucle principale de réception et de traitement des événements Home Assistant
fn run_event_listener_loop(
    conn_info: &HaConnectionInfo,
    token: &str,
    event_tx: &Sender<AgentEvent>,
) -> Result<(), String> {
    let mut stream = connect_ws_stream(conn_info)?;
    // Timeout de lecture de 45 secondes pour tolérer les pings périodiques du serveur HA
    stream.set_read_timeout(Some(Duration::from_secs(45))).map_err(|e| e.to_string())?;

    // 1. Handshake
    let handshake_req = format!(
        "GET /api/websocket HTTP/1.1\r\n\
         Host: {}:{}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: bGlicmV0aWRlZXZlbnRz\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n",
        conn_info.host, conn_info.port
    );
    stream.write_all(handshake_req.as_bytes()).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    let mut response_buf = [0u8; 1024];
    let bytes_read = stream.read(&mut response_buf).map_err(|e| e.to_string())?;
    let resp_str = String::from_utf8_lossy(&response_buf[..bytes_read]);
    if !resp_str.contains("101") {
        return Err(format!("Handshake rejeté : {}", resp_str.lines().next().unwrap_or("")));
    }

    // 2. Auth Required
    let auth_req_msg = read_ws_frame(&mut stream).map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&auth_req_msg).unwrap_or_default();
    if v.get("type").and_then(|t| t.as_str()) != Some("auth_required") {
        return Err("Attente auth_required échouée".to_string());
    }

    // 3. Envoi token
    let auth_payload = serde_json::json!({ "type": "auth", "access_token": token }).to_string();
    send_ws_masked_text_frame(&mut stream, &auth_payload).map_err(|e| e.to_string())?;

    // 4. Auth OK
    let auth_ok_msg = read_ws_frame(&mut stream).map_err(|e| e.to_string())?;
    let ok_val: serde_json::Value = serde_json::from_str(&auth_ok_msg).unwrap_or_default();
    if ok_val.get("type").and_then(|t| t.as_str()) != Some("auth_ok") {
        return Err("Auth refusée".to_string());
    }

    println!("[HA Listener] Connecté avec succès à {} (TLS: {})", conn_info.host, conn_info.is_tls);

    // 5. Abonnement aux événements de changement d'état (state_changed)
    let sub_payload = serde_json::json!({
        "id": 2,
        "type": "subscribe_events",
        "event_type": "state_changed"
    }).to_string();
    send_ws_masked_text_frame(&mut stream, &sub_payload).map_err(|e| e.to_string())?;

    // 6. Boucle d'écoute
    loop {
        let frame = match read_ws_frame(&mut stream) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => {
                // Envoi d'un ping pour garder la connexion active
                let ping_msg = serde_json::json!({ "id": 99, "type": "ping" }).to_string();
                if send_ws_masked_text_frame(&mut stream, &ping_msg).is_err() {
                    return Err("Échec du ping WebSocket".to_string());
                }
                continue;
            }
            Err(e) => return Err(format!("Erreur flux: {e}")),
        };

        if let Ok(json_msg) = serde_json::from_str::<serde_json::Value>(&frame) {
            if json_msg.get("type").and_then(|t| t.as_str()) == Some("event") {
                process_ha_incoming_event(&json_msg, event_tx);
            }
        }
    }
}

/// Analyse les événements entrants et notifie immédiatement Libertide en cas d'alerte critique
fn process_ha_incoming_event(event_msg: &serde_json::Value, event_tx: &Sender<AgentEvent>) {
    let event_data = match event_msg.pointer("/event/data") {
        Some(d) => d,
        None => return,
    };

    let entity_id = event_data.get("entity_id").and_then(|e| e.as_str()).unwrap_or("");
    let new_state = event_data.pointer("/new_state/state").and_then(|s| s.as_str()).unwrap_or("");
    let friendly_name = event_data.pointer("/new_state/attributes/friendly_name")
        .and_then(|f| f.as_str())
        .unwrap_or(entity_id);

    let ent_low = entity_id.to_lowercase();
    let state_low = new_state.to_lowercase();

    // Détection des alertes de sécurité & santé : Chutes, Détecteur de fumée/CO, Appel soignant, Sonnette
    let is_alert_state = state_low == "on" || state_low == "problem" || state_low == "alarm" || state_low == "detected" || state_low == "true";

    if is_alert_state {
        let alert_text = if ent_low.contains("fall") || ent_low.contains("chute") {
            Some(format!("🚨 ALERTE MÉDICALE : Chute détectée ({friendly_name}) !"))
        } else if ent_low.contains("smoke") || ent_low.contains("fumee") || ent_low.contains("fumée") || ent_low.contains("fire") || ent_low.contains("incendie") {
            Some(format!("🔥 ALERTE INCENDIE : Détection de fumée sur {friendly_name} !"))
        } else if ent_low.contains("co_") || ent_low.contains("carbon_monoxide") || ent_low.contains("monoxyde") {
            Some(format!("⚠️ DANGER : Alerte monoxyde de carbone sur {friendly_name} !"))
        } else if ent_low.contains("doorbell") || ent_low.contains("sonnette") {
            Some(format!("🔔 On sonne à la porte ({friendly_name})."))
        } else if ent_low.contains("call") || ent_low.contains("appel") || ent_low.contains("sos") || ent_low.contains("urgence") {
            Some(format!("🆘 Appel d'urgence soignant activé ({friendly_name}) !"))
        } else {
            None
        };

        if let Some(msg) = alert_text {
            eprintln!("[HA Alerte Sécurité] {msg}");
            let _ = event_tx.send(AgentEvent::SilentNarration(msg));
        }
    }
}
/// Exécute un appel de service via l'API REST locale (`POST /api/services/{domain}/{service}`)
pub fn call_home_assistant_rest(
    domain: &str,
    service: &str,
    entity_id: Option<&str>,
    data: Option<&serde_json::Value>,
) -> Result<String, String> {
    let token = get_home_assistant_token();
    if token.is_empty() {
        return Err(t!("home_automation.token_missing").to_string());
    }

    let base_url = get_home_assistant_url();
    let endpoint = format!("{base_url}/api/services/{domain}/{service}");

    let mut body = serde_json::Map::new();
    if let Some(ent) = entity_id {
        body.insert("entity_id".to_string(), serde_json::Value::String(ent.to_string()));
    }
    if let Some(extra_data) = data {
        if let Some(obj) = extra_data.as_object() {
            for (k, v) in obj {
                body.insert(k.clone(), v.clone());
            }
        }
    }

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Runtime Tokio: {e}"))?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(3000))
        .build()
        .map_err(|e| format!("Client HTTP: {e}"))?;

    let res: Result<String, String> = rt.block_on(async {
        let resp = client
            .post(&endpoint)
            .bearer_auth(token.trim())
            .json(&serde_json::Value::Object(body))
            .send()
            .await
            .map_err(|e| format!("Connexion REST Home Assistant impossible : {e}"))?;

        if resp.status().is_success() {
            let all_str = t!("home_automation.all_entities").to_string();
            let ent_desc = entity_id.unwrap_or(&all_str);
            let domain_clean = domain;
            Ok(t!("home_automation.action_sent_rest", domain = domain_clean, service = service, entity = ent_desc).to_string())
        } else {
            let err_body = resp.text().await.unwrap_or_default();
            Err(format!("Erreur HTTP Home Assistant: {err_body}"))
        }
    });

    res
}

/// Normalise les services et verbes domotiques usuels dans toutes les langues supportées
pub fn normalize_ha_service(service: &str) -> &str {
    match service.trim().to_lowercase().as_str() {
        // Allumer / Activer
        "on" | "turn_on" | "turn-on" | "switch_on" | "enable" | "activate" | "start"
        | "allumer" | "activer" | "allume" | "active"
        | "einschalten" | "anschalten" | "an" | "ein" | "aktiviere" | "aktivieren"
        | "encender" | "activar" | "prender" | "enciende" | "activa"
        | "accendere" | "accendi" | "attivare" | "attiva"
        | "ligar" | "liga" | "acender" | "ativa"
        | "включить" | "включи" | "активировать"
        | "点灯" | "つける" | "点ける" | "オン" | "起動"
        | "打开" | "开启" | "开" => "turn_on",

        // Éteindre / Désactiver
        "off" | "turn_off" | "turn-off" | "switch_off" | "disable" | "deactivate"
        | "eteindre" | "éteindre" | "desactiver" | "désactiver" | "éteins" | "eteins" | "desactive" | "désactive"
        | "ausschalten" | "abschalten" | "aus" | "deaktivieren" | "deaktiviere"
        | "apagar" | "desactiva" | "apaga"
        | "spegnere" | "spegni" | "disattiva"
        | "desligar" | "desliga" | "desativa"
        | "выключить" | "выключи" | "отключить" | "погасить"
        | "消灯" | "けす" | "消す" | "オフ" | "停止"
        | "关闭" | "关掉" | "关" => "turn_off",

        // Ouvrir / Monter (volets, stores, rideaux)
        "open" | "open_cover" | "up" | "raise"
        | "ouvrir" | "ouvre" | "monter" | "monte" | "lever"
        | "öffnen" | "oeffnen" | "auf" | "hoch" | "hochfahren"
        | "abrir" | "abre" | "subir" | "sube"
        | "aprire" | "apri" | "alzare" | "alza" | "su"
        | "suba" | "levantar"
        | "открыть" | "открой" | "поднять" | "подними" | "вверх"
        | "開く" | "あける" | "開ける" | "上げる"
        | "升起" | "拉开" => "open_cover",

        // Fermer / Descendre (volets, stores, rideaux)
        "close" | "close_cover" | "down" | "lower"
        | "fermer" | "ferme" | "descendre" | "descends" | "baisser" | "baisse"
        | "schließen" | "schliessen" | "zu" | "runter" | "herunterfahren"
        | "cerrar" | "cierra" | "bajar" | "baja"
        | "chiudere" | "chiudi" | "abbassare" | "abbassa" | "giù" | "giu"
        | "fechar" | "fecha" | "descer" | "desça" | "abaixar"
        | "закрыть" | "закрой" | "опустить" | "опусти" | "вниз"
        | "閉じる" | "しめる" | "閉める" | "下げる"
        | "降下" | "拉上" | "合上" => "close_cover",

        // Arrêter / Stopper
        "stop" | "stop_cover" | "halt" | "pause"
        | "arreter" | "arrêter" | "arrête" | "arrete"
        | "stopp" | "anhalten"
        | "parar" | "para" | "detener" | "alto"
        | "fermare" | "ferma"
        | "deter"
        | "стоп" | "остановить" | "хватит"
        | "止める" | "ストップ"
        | "暂停" | "停" => "stop_cover",

        // Thermostat & Température
        "temperature" | "temp" | "température" | "set_temperature" | "thermostat" | "heat" | "cool"
        | "chauffer" | "climatiser" | "temperatur" | "grad" | "heizen" | "clima" | "grados" | "gradi" | "graus"
        | "температура" | "градус" | "градусы" | "温度" | "設定温度" | "设置温度" => "set_temperature",

        // Bascule (toggle)
        "toggle" | "basculer" | "bascule" | "umschalten" | "alternar" | "commuta" | "переключить" | "切替" | "切换" => "toggle",

        // Envoi KNX / Écriture de propriété BACnet
        "send" | "knx_send" | "envoyer" | "write" | "ecrire" | "écrire" => "send",
        "write_property" | "write_prop" => "write_property",

        _ => service,
    }
}

/// Normalise les domaines d'équipements domotiques usuels dans toutes les langues supportées
pub fn normalize_ha_domain(domain: &str) -> &str {
    match domain.trim().to_lowercase().as_str() {
        // Éclairage & Lampes
        "light" | "lights" | "lamp" | "lamps" | "lighting"
        | "lumiere" | "lumière" | "lumières" | "lumieres" | "lampe" | "lampes" | "éclairage" | "eclairage"
        | "licht" | "lichter" | "beleuchtung"
        | "luz" | "luces" | "lámpara" | "lampara" | "iluminacion" | "iluminación"
        | "luce" | "luci" | "lampada" | "lampade" | "illuminazione"
        | "lâmpada" | "iluminação" | "iluminacao"
        | "свет" | "лампа" | "лампочка" | "освещение"
        | "照明" | "電気" | "ライト"
        | "灯" | "电灯" => "light",

        // Ouvrants, Volets & Stores
        "cover" | "covers" | "blind" | "blinds" | "shutter" | "shutters" | "curtain" | "curtains"
        | "volet" | "volets" | "store" | "stores" | "rideau" | "rideaux"
        | "rollladen" | "rolladen" | "jalousie" | "jalousien" | "rollo" | "rollos" | "vorhang"
        | "persiana" | "persianas" | "cortina" | "cortinas" | "toldo"
        | "tapparella" | "tapparelle" | "tenda" | "tende"
        | "estore" | "estores"
        | "жалюзи" | "шторы" | "рольставни" | "занавески"
        | "シャッター" | "ブラインド" | "カーテン"
        | "百叶窗" | "窗帘" | "卷帘" => "cover",

        // Thermostat & Climatisation
        "climate" | "hvac" | "thermostat" | "heater" | "heating" | "ac" | "air_conditioner"
        | "chauffage" | "clim" | "climatisation" | "radiateur"
        | "klima" | "klimaanlage" | "heizung"
        | "climatizador" | "calefaccion" | "calefacción" | "aire"
        | "climatizzatore" | "riscaldamento" | "aria_condizionata"
        | "ar_condicionado" | "aquecimento"
        | "климат" | "кондиционер"| "отопление"| "обогреватель"
        | "エアコン" | "暖房" | "冷房" | "空調" | "サーモスタット"
        | "空调" | "暖气" | "恒温器" | "温控器" => "climate",

        // Prises, Interrupteurs & Lit médicalisé
        "switch" | "switches" | "plug" | "plugs" | "socket" | "outlet" | "bed" | "medical_bed"
        | "prise" | "prises" | "interrupteur" | "interrupteurs" | "lit" | "lit_medicalise" | "lit_médicalisé"
        | "schalter" | "steckdose" | "steckdosen" | "bett" | "pflegebett"
        | "enchufe" | "enchufes" | "cama" | "cama_articulada"
        | "presa" | "prese" | "letto" | "letto_articolato"
        | "tomada" | "tomadas"
        | "розетка" | "выключатель" | "кровать" | "медицинская_кровать"
        | "コンセント" | "プラグ" | "ベッド"
        | "插座" | "床" | "护理床" => "switch",

        // Ventilateurs
        "fan" | "fans" | "ventilateur" | "ventilateurs" | "ventilator" | "lüfter" | "ventilador" | "ventilatore" | "вентилятор" | "扇風機" | "风扇" => "fan",

        // Boutons
        "button" | "bouton" | "knopf" | "botón" | "pulsante" | "botão" | "кнопка" | "ボタン" | "按钮" => "button",

        // Protocoles industriels
        "knx" | "eib" | "bus_knx" => "knx",
        "bacnet" | "gtb" | "gtc" | "bacnet_ip" => "bacnet",

        _ => domain,
    }
}

/// Point d'entrée universel pour exécuter une action de domotique avec bascule WebSocket -> REST
pub fn call_home_assistant_service(
    domain: &str,
    service: &str,
    entity_id: Option<&str>,
    data: Option<&serde_json::Value>,
) -> String {
    let norm_domain = normalize_ha_domain(domain);
    let norm_service = normalize_ha_service(service);

    // 1. Essai prioritaire via WebSocket direct
    match call_home_assistant_websocket(norm_domain, norm_service, entity_id, data) {
        Ok(msg) => {
            println!("[Home Automation] {msg}");
            msg
        }
        Err(ws_err) => {
            eprintln!("[Home Automation] Repli REST après échec WebSocket : {ws_err}");
            // 2. Repli immédiat sur l'API REST locale
            match call_home_assistant_rest(norm_domain, norm_service, entity_id, data) {
                Ok(msg) => {
                    println!("[Home Automation] {msg}");
                    msg
                }
                Err(rest_err) => {
                    let err = t!("home_automation.control_failed", error = rest_err).to_string();
                    eprintln!("[Home Automation] {err}");
                    err
                }
            }
        }
    }
}

/// Point d'entrée multi-protocoles avec prise en charge directe de KNX, BACnet et Matter
pub fn call_home_control_multi(
    protocol: Option<&str>,
    domain: &str,
    service: &str,
    entity_id: Option<&str>,
    address: Option<&str>,
    data: Option<&serde_json::Value>,
) -> String {
    let proto_clean = protocol.unwrap_or("").trim().to_lowercase();
    let is_knx = proto_clean == "knx" || domain.eq_ignore_ascii_case("knx");
    let is_bacnet = proto_clean == "bacnet" || domain.eq_ignore_ascii_case("bacnet");
    let is_matter = proto_clean == "matter" || domain.eq_ignore_ascii_case("matter");

    // 1. Branche KNX directe ou via Home Assistant knx.send
    if is_knx {
        let raw_addr = address.or_else(|| {
            data.and_then(|d| d.get("address")).and_then(|a| a.as_str())
        }).or(entity_id);

        let resolved_addr_str = raw_addr.map(resolve_knx_alias);
        if let Some(grp_addr) = resolved_addr_str.as_deref() {
            let val_u8: u8 = data
                .and_then(|d| d.get("payload").or_else(|| d.get("value")))
                .and_then(|v| v.as_u64())
                .map(|n| n as u8)
                .unwrap_or_else(|| {
                    let s_norm = normalize_ha_service(service);
                    if s_norm == "turn_off" || s_norm == "close_cover" { 0 } else { 1 }
                });

            // Tenter d'abord l'intégration officielle Home Assistant knx.send si connectée
            let token = get_home_assistant_token();
            if !token.is_empty() {
                let mut knx_data = serde_json::json!({
                    "address": grp_addr,
                    "payload": val_u8
                });
                if let Some(extra) = data {
                    if let Some(obj) = extra.as_object() {
                        for (k, v) in obj {
                            knx_data[k] = v.clone();
                        }
                    }
                }
                let res_hass = call_home_assistant_service("knx", "send", None, Some(&knx_data));
                let res_lower = res_hass.to_lowercase();
                if !res_lower.contains("erreur") && !res_lower.contains("error") && !res_lower.contains("impossible") {
                    set_knx_state(grp_addr, val_u8 != 0);
                    if let Some(r_addr) = raw_addr {
                        set_knx_state(r_addr, val_u8 != 0);
                    }
                    return t!("home_automation.knx_sent_hass", addr = grp_addr, value = val_u8).to_string();
                }
            }

            // Repli / transmission directe UDP vers le routeur KNXnet/IP
            match send_knx_direct_udp(grp_addr, val_u8) {
                Ok(()) => {
                    set_knx_state(grp_addr, val_u8 != 0);
                    if let Some(r_addr) = raw_addr {
                        set_knx_state(r_addr, val_u8 != 0);
                    }
                    t!("home_automation.knx_sent_direct", addr = grp_addr, value = val_u8).to_string()
                },
                Err(err) => t!("home_automation.knx_send_failed", err = err).to_string(),
            }
        } else if let Some(ent) = entity_id {
            call_home_assistant_service("light", service, Some(ent), data)
        } else {
            t!("home_automation.knx_specify_addr").to_string()
        }
    } else if is_bacnet {
        // 2. Branche BACnet/IP native prioritaire
        let target_host = address
            .or_else(|| data.and_then(|d| d.get("address")).and_then(|a| a.as_str()))
            .unwrap_or("");
        let host_to_use = if target_host.is_empty() { get_bacnet_gateway_ip() } else { target_host.to_string() };

        let obj_type_str = data
            .and_then(|d| d.get("object_type").or_else(|| d.get("type")))
            .and_then(|v| v.as_str())
            .unwrap_or("binary_output");
        let obj_type = BacnetObjectType::from_str(obj_type_str).unwrap_or(BacnetObjectType::BinaryOutput);

        let instance = data
            .and_then(|d| d.get("instance").or_else(|| d.get("id")))
            .and_then(|v| v.as_u64())
            .map(|n| n as u32)
            .unwrap_or(1);

        let priority = data
            .and_then(|d| d.get("priority"))
            .and_then(|v| v.as_u64())
            .map(|n| n as u8);

        let val = if let Some(v_f) = data.and_then(|d| d.get("value").or_else(|| d.get("temperature"))).and_then(|v| v.as_f64()) {
            BacnetValue::Real(v_f as f32)
        } else if let Some(v_b) = data.and_then(|d| d.get("value")).and_then(|v| v.as_bool()) {
            BacnetValue::Boolean(v_b)
        } else {
            let s_norm = normalize_ha_service(service);
            BacnetValue::Boolean(s_norm != "turn_off" && s_norm != "close_cover")
        };

        match NativeBacnetClient::send_write_property(&host_to_use, obj_type, instance, 85, val, priority) {
            Ok(()) => {
                let ent_desc = entity_id.unwrap_or("actionneur_bacnet");
                format!("Commande BACnet/IP exécutée avec succès sur {ent_desc} ({obj_type:?} instance {instance}).")
            }
            Err(err) => {
                eprintln!("[BACnet Natif] Repli Home Assistant après : {err}");
                let default_device = t!("home_automation.bacnet_default_device").to_string();
                let ent_desc = entity_id.unwrap_or(&default_device);
                let s_norm = normalize_ha_service(service);
                let res = call_home_assistant_service(domain, s_norm, entity_id, data);
                let res_lower = res.to_lowercase();
                if !res_lower.contains("erreur") && !res_lower.contains("error") && !res_lower.contains("impossible") {
                    t!("home_automation.bacnet_sent_success", entity = ent_desc).to_string()
                } else {
                    format!("Échec de commande BACnet : {err}")
                }
            }
        }
    } else if is_matter {
        // 3. Branche Matter locale directe
        let target_ip = address
            .or_else(|| data.and_then(|d| d.get("address")).and_then(|a| a.as_str()))
            .unwrap_or("");
        let ip_to_use = if target_ip.is_empty() { get_matter_device_ip() } else { target_ip.to_string() };

        let cluster_id = NativeMatterController::resolve_cluster(domain);
        let s_norm = normalize_ha_service(service);

        let (command_id, payload): (u8, Vec<u8>) = match cluster_id {
            MatterClusterId::OnOff => {
                let cmd = if s_norm == "turn_off" { 0x00 } else if s_norm == "turn_on" { 0x01 } else { 0x02 };
                (cmd, Vec::new())
            }
            MatterClusterId::LevelControl => {
                let level = data.and_then(|d| d.get("level").or_else(|| d.get("brightness_pct"))).and_then(|v| v.as_u64()).unwrap_or(100) as u8;
                (0x04, vec![level, 0x00, 0x00]) // MoveToLevelWithOnOff
            }
            MatterClusterId::WindowCovering => {
                let cmd = if s_norm == "close_cover" { 0x01 } else if s_norm == "stop_cover" { 0x02 } else { 0x00 };
                (cmd, Vec::new())
            }
            MatterClusterId::Thermostat => {
                let temp = data.and_then(|d| d.get("temperature")).and_then(|v| v.as_f64()).unwrap_or(21.0);
                let raw_val = (temp * 100.0) as i16;
                let mut p = Vec::new();
                p.extend_from_slice(&raw_val.to_le_bytes());
                (0x00, p)
            }
        };

        match NativeMatterController::send_cluster_command(&ip_to_use, cluster_id, command_id, &payload) {
            Ok(()) => {
                let ent_desc = entity_id.unwrap_or("equipement_matter");
                format!("Commande Matter locale envoyée sur {ent_desc} ({cluster_id:?}, commande 0x{command_id:02X}).")
            }
            Err(err) => {
                eprintln!("[Matter Natif] Repli Home Assistant après : {err}");
                let norm_d = normalize_ha_domain(domain);
                let norm_s = normalize_ha_service(service);
                call_home_assistant_service(norm_d, norm_s, entity_id, data)
            }
        }
    } else {
        // 4. Domotique générale (Home Assistant / Zigbee)
        let norm_d = normalize_ha_domain(domain);
        let norm_s = normalize_ha_service(service);
        call_home_assistant_service(norm_d, norm_s, entity_id, data)
    }
}

/// Verrouille la session du système d'exploitation de manière sécurisée
pub fn lock_workstation_os() {
    #[cfg(windows)]
    unsafe {
        extern "system" {
            fn LockWorkStation() -> windows::Win32::Foundation::BOOL;
        }
        let _ = LockWorkStation();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("pmset").arg("displaysleepnow").status();
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("loginctl").args(["lock-session"]).status()
            .or_else(|_| std::process::Command::new("xdg-screensaver").arg("lock").status());
    }
}

/// Coupe l'ensemble des flux audio et multimédia système
pub fn mute_all_audio_os() {
    #[cfg(windows)]
    {
        const VK_MEDIA_STOP: VIRTUAL_KEY = VIRTUAL_KEY(0xB2);
        const VK_VOLUME_MUTE: VIRTUAL_KEY = VIRTUAL_KEY(0xAD);
        crate::automation::send_hotkey(&[], VK_MEDIA_STOP);
        crate::automation::send_hotkey(&[], VK_VOLUME_MUTE);
        unsafe {
            let _ = crate::ui::mute_other_audio_sessions();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("osascript")
            .args(["-e", "set volume output muted true"])
            .spawn();
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("pactl")
            .args(["set-sink-mute", "@DEFAULT_SINK@", "1"])
            .spawn();
    }
}

/// Centre la fenêtre d'écriture ou l'éditeur actif pour une ergonomie optimale
pub fn center_writing_window_os() {
    #[cfg(windows)]
    {
        let user_windows = crate::window_util::list_user_windows();
        let target_hwnd = crate::window_util::get_active_or_best_window(&user_windows);
        if let Some(hwnd) = target_hwnd {
            let wa = crate::window_util::get_desktop_work_area();
            let wa_w = wa.right - wa.left;
            let wa_h = wa.bottom - wa.top;
            let target_w = (wa_w * 7) / 10;
            let target_h = (wa_h * 8) / 10;
            let x = wa.left + (wa_w - target_w) / 2;
            let y = wa.top + (wa_h - target_h) / 2;
            crate::window_util::apply_window_rect(hwnd, x, y, target_w, target_h);
            crate::automation::force_foreground_window(hwnd);
        }
    }
    #[cfg(not(windows))]
    {
        let user_windows = crate::window_util::list_user_windows();
        if let Some(target) = crate::window_util::get_active_or_best_window(&user_windows) {
            crate::window_util::apply_window_rect(&target, 150, 100, 1100, 750);
            crate::automation::force_foreground_window(&target);
        }
    }
}

/// Exécute le scénario Mode Sommeil
pub fn execute_sleep_scene() -> String {
    println!("[Home Automation Scene] 🌙 Déclenchement du Mode Sommeil...");

    // 1. Inclinaison à plat du lit médicalisé (via HASS ou télégramme KNX)
    let bed_flat_ent = std::env::var("HASS_BED_FLAT_ENTITY").ok()
        .or_else(|| read_env_var_from_file(".env", "HASS_BED_FLAT_ENTITY"))
        .or_else(|| std::env::var("HASS_BED_ENTITY").ok())
        .unwrap_or_else(|| "switch.lit_medicalise_plat".to_string());
    let _ = call_home_control_multi(None, "switch", "turn_on", Some(&bed_flat_ent), Some("lit_plat"), None);

    // 2. Fermeture des volets roulants
    let cover_ent = std::env::var("HASS_COVERS_ENTITY").ok()
        .or_else(|| read_env_var_from_file(".env", "HASS_COVERS_ENTITY"))
        .unwrap_or_else(|| "cover.chambre".to_string());
    let _ = call_home_control_multi(None, "cover", "close_cover", Some(&cover_ent), Some("volets"), None);

    // 3. Extinction des lumières
    let light_ent = std::env::var("HASS_LIGHTS_ENTITY").ok()
        .or_else(|| read_env_var_from_file(".env", "HASS_LIGHTS_ENTITY"))
        .unwrap_or_else(|| "light.chambre".to_string());
    let _ = call_home_control_multi(None, "light", "turn_off", Some(&light_ent), Some("lumieres"), None);

    // 4. Coupure audio complète
    mute_all_audio_os();

    // 5. Verrouillage de la session
    lock_workstation_os();

    t!("home_automation.scene_sleep_activated").to_string()
}

/// Exécute le scénario Mode Repas / Travail
pub fn execute_meal_work_scene() -> String {
    println!("[Home Automation Scene] 🥣 Déclenchement du Mode Repas / Travail...");

    // 1. Relèvement de la tête de lit médicalisé
    let bed_head_ent = std::env::var("HASS_BED_HEAD_ENTITY").ok()
        .or_else(|| read_env_var_from_file(".env", "HASS_BED_HEAD_ENTITY"))
        .unwrap_or_else(|| "switch.lit_medicalise_tete".to_string());
    let _ = call_home_control_multi(None, "switch", "turn_on", Some(&bed_head_ent), Some("lit_tete"), None);

    // 2. Éclairage adapté de travail / lecture (85% de luminosité)
    let light_ent = std::env::var("HASS_LIGHTS_ENTITY").ok()
        .or_else(|| read_env_var_from_file(".env", "HASS_LIGHTS_ENTITY"))
        .unwrap_or_else(|| "light.chambre".to_string());
    let light_data = serde_json::json!({ "brightness_pct": 85 });
    let _ = call_home_control_multi(None, "light", "turn_on", Some(&light_ent), Some("lumieres"), Some(&light_data));

    // 3. Ouverture des volets
    let cover_ent = std::env::var("HASS_COVERS_ENTITY").ok()
        .or_else(|| read_env_var_from_file(".env", "HASS_COVERS_ENTITY"))
        .unwrap_or_else(|| "cover.chambre".to_string());
    let _ = call_home_control_multi(None, "cover", "open_cover", Some(&cover_ent), Some("volets"), None);

    // 4. Centrage ergonomique de la fenêtre d'écriture / de travail
    center_writing_window_os();

    "🥣 Mode Repas / Travail activé : Tête de lit relevée, éclairage de travail allumé, volets ouverts et fenêtre centrée à l'écran.".to_string()
}

/// Exécute le scénario Mode Détente
pub fn execute_relax_scene() -> String {
    println!("[Home Automation Scene] 🛋️ Déclenchement du Mode Détente...");

    // Éclairage tamisé à 30%
    let light_ent = std::env::var("HASS_LIGHTS_ENTITY").ok()
        .or_else(|| read_env_var_from_file(".env", "HASS_LIGHTS_ENTITY"))
        .unwrap_or_else(|| "light.chambre".to_string());
    let light_data = serde_json::json!({ "brightness_pct": 30 });
    let _ = call_home_control_multi(None, "light", "turn_on", Some(&light_ent), Some("lumieres"), Some(&light_data));

    "🛋️ Mode Détente activé : Position de repos inclinée et éclairage tamisé à 30%.".to_string()
}

/// Point d'entrée pour exécuter une macro-scène domotique et médicale
pub fn execute_medical_scene(scene_name: &str) -> String {
    let s = scene_name.trim().to_lowercase();
    if s.contains("emergency") || s.contains("urgence") || s.contains("detresse") || s.contains("détresse") || s.contains("sos") || s.contains("soignant") {
        execute_hospital_emergency_scene()
    } else if s.contains("sleep") || s.contains("sommeil") || s.contains("nuit") || s.contains("coucher") || s.contains("dormir") {
        execute_sleep_scene()
    } else if s.contains("meal") || s.contains("work") || s.contains("repas") || s.contains("travail") || s.contains("bureau") || s.contains("redress") {
        execute_meal_work_scene()
    } else if s.contains("relax") || s.contains("detente") || s.contains("détente") || s.contains("repos") {
        execute_relax_scene()
    } else {
        format!("Scénario médical inconnu : '{scene_name}'. Scénarios reconnus : 'emergency' (urgence), 'sleep' (sommeil), 'meal_work' (repas/travail), 'relax' (détente).")
    }
}

/// Vérifie la joignabilité locale de Home Assistant
pub fn test_home_assistant_connection() -> Result<String, String> {
    let token = get_home_assistant_token();
    if token.is_empty() {
        return Err(t!("home_automation.token_missing").to_string());
    }
    let base_url = get_home_assistant_url();
    let endpoint = format!("{base_url}/api/");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(2000))
        .build()
        .map_err(|e| e.to_string())?;

    rt.block_on(async {
        let resp = client.get(&endpoint).bearer_auth(token.trim()).send().await.map_err(|e| e.to_string())?;
        if resp.status().is_success() {
            Ok(t!("home_automation.test_ok", url = base_url).to_string())
        } else {
            Err(format!("Code statut HTTP {}", resp.status()))
        }
    })
}