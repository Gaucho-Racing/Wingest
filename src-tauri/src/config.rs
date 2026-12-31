use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Server {
    #[default]
    Staging,
    Local,
}

impl Server {
    pub fn api_url(self) -> &'static str {
        match self {
            Server::Staging => "https://mapache-staging.racing",
            Server::Local => "http://localhost:10310",
        }
    }

    pub fn mqtt(self) -> MqttEndpoint {
        match self {
            Server::Staging => MqttEndpoint {
                host: "mqtt.mapache-staging.racing",
                port: 8883,
                tls: true,
            },
            Server::Local => MqttEndpoint {
                host: "localhost",
                port: 1883,
                tls: false,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MqttEndpoint {
    pub host: &'static str,
    pub port: u16,
    pub tls: bool,
}
