//! Starting a server: everything that it needs is looked up first, and then one single request makes it.

use anyrig_base::budget::{self, Purpose};
use anyrig_provider_contract::{Failure, FailureKind, Machine, Order};
use anyrig_types::server::Capacity;
use base64::{Engine, prelude::BASE64_STANDARD};
use jiff::SignedDuration;
use roxmltree::Node;
use serde_json::{Value, json};

use crate::{
    Aws,
    call::{Again, Params, filters, param},
    login::word,
    refused::{Refused, unreadable},
    server::{Id, Known, PENDING, SERVER, STATE, Server, started},
    tags,
    wishes::no_price,
    xml,
};

/// The Ubuntu that every server gets. Its long support ends in 2031.
const UBUNTU: &str = "26.04";
/// The tag of the security group that lets ssh in. A person makes it once for each region.
const USE: [&str; 2] = ["anyrig-use", "ssh"];
/// How often a new server is asked for its disk, and the time between.
const LOOKS: u32 = 20;
const PAUSE: SignedDuration = SignedDuration::from_secs(3);

/// What a type is like.
struct Type {
    /// As the place of the images calls it.
    arch: &'static str,
    /// It may use more than its share of the processor, and AWS charges for that unless it is told not to.
    bursts: bool,
}

pub(crate) struct Image {
    pub(crate) id: String,
    /// The name of its own disk. Another name would make a second one.
    pub(crate) root: String,
    /// The least that its disk has to hold, in GB. Ubuntu's image fits every disk that a start asks for.
    pub(crate) gib: u64,
}

/// What a start needs from the account and the region.
struct Needed {
    kind: Type,
    image: Image,
    group: String,
}

/// Looking after a server takes these, and AWS can be asked whether this login may.
const LOOKING: [&str; 3] = [
    "DescribeInstances",
    "DescribeVolumes",
    "DescribeSpotPriceHistory",
];

impl Aws {
    pub(crate) async fn start_server(&self, order: &Order) -> Result<Machine, Failure> {
        // Nothing was started so far, whatever goes wrong here.
        let region = order.region.as_str();
        let needed = async {
            let kind = self.kind(region, &order.server_type).await?;
            let image = self.image_for(order, kind.arch);
            let (image, group) = tokio::try_join!(image, self.group(region))?;
            self.request(order, Needed { kind, image, group }).await
        };
        let params = needed.await.map_err(nothing_started)?;
        let said = self
            .caller
            .ec2(region, "RunInstances", &params, Again::Never)
            .await;
        let said = said.map_err(|refused| self.set_up_first(refused, region))?;
        let server = said.read(started)?;
        // It runs and costs money from here on, so nothing about it waits for a turn.
        let its = budget::with(Purpose::End, self.with_its_disk(region, server));
        Ok(its.await.machine(region))
    }

    /// Asks AWS whether this login may start such a server, and starts none. It names everything that it found
    /// missing, but the start itself is only tried when nothing else is.
    pub(crate) async fn try_start(&self, order: &Order) -> Result<(), Vec<Failure>> {
        let region = order.region.as_str();
        let image = async {
            let kind = self.kind(region, &order.server_type).await?;
            let image = self.image_for(order, kind.arch).await?;
            Ok((kind, image))
        };
        let [servers, disks, spot] = LOOKING.map(|action| self.may(region, action));
        let prices = self.caller.may_ask_for_prices(region);
        let (image, group, prices, servers, disks, spot) =
            tokio::join!(image, self.group(region), prices, servers, disks, spot);
        let mut missing: Vec<Refused> = Vec::new();
        for asked in [prices, servers, disks, spot] {
            missing.extend(asked.err());
        }
        let needed = match (image, group) {
            (Ok((kind, image)), Ok(group)) if missing.is_empty() => Needed { kind, image, group },
            (image, group) => {
                missing.extend(image.err());
                missing.extend(group.err());
                return Err(each_once(missing));
            }
        };
        let asked = self.request(order, needed).await;
        let mut params = asked.map_err(|refused| each_once(vec![refused]))?;
        params.push(param("DryRun", "true"));
        match self.tried(region, "RunInstances", &params).await {
            Ok(()) => Ok(()),
            Err(refused) => Err(vec![self.set_up_first(refused, region)]),
        }
    }

    /// Whether this login may ask for this.
    async fn may(&self, region: &str, action: &'static str) -> Result<(), Refused> {
        self.tried(region, action, &vec![param("DryRun", "true")])
            .await
    }

    /// Asks only whether it would work. AWS says yes with an error of its own.
    async fn tried(
        &self,
        region: &str,
        action: &'static str,
        params: &Params,
    ) -> Result<(), Refused> {
        let asked = self.caller.ec2(region, action, params, Again::WhenTooMany);
        match asked.await {
            Err(refused) if refused.code == "DryRunOperation" => Ok(()),
            Err(refused) => Err(refused),
            Ok(_) => Err(unreadable(action, "it does not say that it only tried")),
        }
    }

    /// The disk of a new server shows a moment after the server. Without it nobody could say later that all of
    /// it is gone, so it is waited for. A server that never shows one is given back as it is, and without a
    /// disk its end is never proved.
    async fn with_its_disk(&self, region: &str, mut server: Server) -> Server {
        for _ in 0..LOOKS {
            if server.own_disk().is_some() {
                break;
            }
            let id = Id {
                region,
                instance: &server.instance,
            };
            if let Ok(Known::Server(now)) = self.caller.server(id).await {
                server = *now;
            } else {
                self.caller.clock.sleep(PAUSE).await;
                continue;
            }
            if server.own_disk().is_none() {
                self.caller.clock.sleep(PAUSE).await;
            }
        }
        server
    }

    /// The one request of a start.
    async fn request(&self, order: &Order, needed: Needed) -> Result<Params, Refused> {
        let Needed { kind, image, group } = needed;
        let region = order.region.as_str();
        let (disk, bid) = self.wished(order, image.gib).await?;
        let project = order.project.as_deref().map(tags::value);
        let mut tags = vec![
            (SERVER, order.tag.as_str().to_owned()),
            (STATE, PENDING.to_owned()),
            ("Name", order.name.clone()),
            (tags::END, tags::time(order.end)),
        ];
        // AWS shows an empty value, and it would say nothing.
        tags.extend(
            project
                .filter(|project| !project.is_empty())
                .map(|project| (tags::PROJECT, project)),
        );
        let mut params: Params = [
            ("ImageId", image.id.as_str()),
            ("InstanceType", &order.server_type),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            // AWS starts one server for it, however often the request arrives.
            ("ClientToken", order.tag.as_str()),
            ("SecurityGroupId.1", &group),
            ("UserData", &BASE64_STANDARD.encode(&order.boot)),
            // Turned off is ended for good. Without this a server that turns itself off keeps its disk.
            ("InstanceInitiatedShutdownBehavior", "terminate"),
            ("BlockDeviceMapping.1.DeviceName", &image.root),
            ("BlockDeviceMapping.1.Ebs.VolumeType", "gp3"),
            ("BlockDeviceMapping.1.Ebs.VolumeSize", &disk.to_string()),
            ("BlockDeviceMapping.1.Ebs.DeleteOnTermination", "true"),
            // What a program on the server fetches for somebody else cannot read the data of the start.
            ("MetadataOptions.HttpTokens", "required"),
            ("MetadataOptions.HttpPutResponseHopLimit", "1"),
        ]
        .map(|(name, value)| param(name, value))
        .into();
        for (i, thing) in (1..).zip(["instance", "volume"]) {
            params.push(param(format!("TagSpecification.{i}.ResourceType"), thing));
            for (j, (key, value)) in (1..).zip(&tags) {
                params.push(param(format!("TagSpecification.{i}.Tag.{j}.Key"), *key));
                params.push(param(format!("TagSpecification.{i}.Tag.{j}.Value"), value));
            }
        }
        if kind.bursts {
            params.push(param("CreditSpecification.CpuCredits", "standard"));
        }
        if order.capacity == Capacity::Spot {
            let most = match bid {
                Some(bid) => bid,
                None => {
                    let prices = self.caller.prices_of(region, &order.server_type).await?;
                    let most = prices.most(&order.server_type);
                    most.ok_or_else(|| no_price(&order.server_type, region))?
                }
            };
            params.extend(
                [
                    ("MarketType", "spot"),
                    ("SpotOptions.SpotInstanceType", "one-time"),
                    ("SpotOptions.InstanceInterruptionBehavior", "terminate"),
                    ("SpotOptions.MaxPrice", &most),
                ]
                .map(|(name, value)| param(format!("InstanceMarketOptions.{name}"), value)),
            );
        }
        Ok(params)
    }

    /// Ubuntu's image, or the one of this account that the person named.
    async fn image_for(&self, order: &Order, arch: &str) -> Result<Image, Refused> {
        match &order.wishes.image {
            Some(own) => self.caller.own_image(&order.region, own, arch).await,
            None => self.image(&order.region, arch).await,
        }
    }

    async fn kind(&self, region: &str, name: &str) -> Result<Type, Refused> {
        let action = "DescribeInstanceTypes";
        let params = vec![param("InstanceType.1", name)];
        let said = self
            .caller
            .ec2(region, action, &params, Again::WhenBusy)
            .await?;
        let (archs, bursts) = said.read(|root| {
            let types = xml::items(root, "instanceTypeSet")?;
            let [one] = types.as_slice() else {
                return Err(format!("it has {} types", types.len()));
            };
            let archs = one
                .children()
                .find(|child| child.tag_name().name() == "processorInfo");
            let archs = archs.ok_or("it has no processorInfo")?;
            let archs = xml::items(archs, "supportedArchitectures")?;
            let archs = archs
                .iter()
                .filter_map(Node::text)
                .map(|text| text.trim().to_owned());
            let archs: Vec<_> = archs.collect();
            Ok((archs, xml::flag(*one, "burstablePerformanceSupported")?))
        })?;
        let arch = archs.iter().find_map(|arch| match arch.as_str() {
            "x86_64" => Some("amd64"),
            "arm64" => Some("arm64"),
            _ => None,
        });
        let arch = arch.ok_or_else(|| {
            let why = format!(
                "{name} runs {}, and there is no Ubuntu for that",
                archs.join(" and ")
            );
            Failure::new(FailureKind::Unsupported, why)
        })?;
        Ok(Type { arch, bursts })
    }

    /// The newest image, from the place where Ubuntu's maker and AWS publish it.
    async fn image(&self, region: &str, arch: &str) -> Result<Image, Refused> {
        let name = format!(
            "/aws/service/canonical/ubuntu/server/{UBUNTU}/stable/current/{arch}/hvm/ebs-gp3/ami-id"
        );
        let (target, body) = ("AmazonSSM.GetParameter", json!({ "Name": name }));
        let found = self.caller.json((region, "ssm"), target, &body).await?;
        let id = found.pointer("/Parameter/Value").and_then(Value::as_str);
        let id = id.filter(|id| id.starts_with("ami-"));
        let id = id.ok_or_else(|| unreadable("ssm:GetParameter", "it names no image"))?;
        let params = vec![param("ImageId.1", id)];
        let said = self
            .caller
            .ec2(region, "DescribeImages", &params, Again::WhenBusy)
            .await?;
        let root = said.read(|root| {
            let images = xml::items(root, "imagesSet")?;
            let [image] = images.as_slice() else {
                return Err(format!("it has {} images", images.len()));
            };
            xml::needed(*image, "rootDeviceName").map(str::to_owned)
        })?;
        Ok(Image {
            id: id.to_owned(),
            root,
            gib: 0,
        })
    }

    /// The security group that lets ssh in, in the network that a server gets when nobody names another one.
    async fn group(&self, region: &str) -> Result<String, Refused> {
        let params = filters(&[("is-default", &["true"])]);
        let read = |root: Node<'_, '_>| {
            let all = xml::items(root, "vpcSet")?;
            all.iter()
                .map(|one| xml::needed(*one, "vpcId").map(str::to_owned))
                .collect()
        };
        let networks: Vec<String> = self
            .caller
            .all(region, "DescribeVpcs", params, read)
            .await?;
        let Some(network) = networks.first() else {
            return Err(self.no_network(region).into());
        };
        let params = filters(&[
            ("vpc-id", &[network]),
            (&format!("tag:{}", USE[0]), &[USE[1]]),
        ]);
        let read = |root: Node<'_, '_>| {
            let all = xml::items(root, "securityGroupInfo")?;
            let group = |one: &Node<'_, '_>| {
                let rules = xml::items(*one, "ipPermissions")?;
                let id = xml::needed(*one, "groupId")?.to_owned();
                Ok((id, rules.iter().any(|rule| lets_ssh_in(*rule))))
            };
            all.iter().map(group).collect()
        };
        let groups: Vec<(String, bool)> = self
            .caller
            .all(region, "DescribeSecurityGroups", params, read)
            .await?;
        let place = format!(
            "--region {} --profile {}",
            word(region),
            word(&self.caller.login.profile)
        );
        let make = format!(
            "aws ec2 create-security-group {place} --vpc-id {network} --group-name anyrig-ssh \
             --description 'ssh for anyrig' --tag-specifications \
             'ResourceType=security-group,Tags=[{{Key={},Value={}}}]'",
            USE[0], USE[1]
        );
        let open = |group: &str| {
            format!(
                "aws ec2 authorize-security-group-ingress {place} {group} --protocol tcp --port 22 --cidr \
                 \"$(curl -s https://checkip.amazonaws.com)/32\""
            )
        };
        let (why, fix) = match groups.as_slice() {
            [(id, true)] => return Ok(id.clone()),
            [(id, false)] => (
                format!("Security group {id} in {region} lets no ssh in"),
                format!("Let it in from here: {}", open(&format!("--group-id {id}"))),
            ),
            [] => (
                format!(
                    "AWS has no security group for anyrig in {region}, so no server there could be reached"
                ),
                format!(
                    "Make it once: {make} && {}",
                    open("--group-name anyrig-ssh")
                ),
            ),
            many => (
                format!(
                    "{} security groups in {region} have the tag {}={}, and anyrig takes only one",
                    many.len(),
                    USE[0],
                    USE[1]
                ),
                format!(
                    "Take the tag off the others: aws ec2 delete-tags {place} --tags Key={} --resources <group>",
                    USE[0]
                ),
            ),
        };
        Err(Failure::new(FailureKind::NotSetUp, why)
            .with_fix(fix)
            .into())
    }

    fn no_network(&self, region: &str) -> Failure {
        let why = format!("This account has no default network in {region}");
        Failure::new(FailureKind::NotSetUp, why).with_fix(format!(
            "Make it once: aws ec2 create-default-vpc --region {} --profile {}",
            word(region),
            word(&self.caller.login.profile)
        ))
    }

    /// The same refusal, with what a person can do when the account lacks something.
    fn set_up_first(&self, refused: Refused, region: &str) -> Failure {
        match refused.code.as_str() {
            "DefaultVpcDoesNotExist" => self.no_network(region),
            _ => refused.failure,
        }
    }
}

/// Whether a rule of a security group opens the port of ssh to somebody.
fn lets_ssh_in(rule: Node<'_, '_>) -> bool {
    let port = |name: &str| xml::text(rule, name).and_then(|port| port.parse::<i32>().ok());
    match xml::text(rule, "ipProtocol") {
        Some("-1") => true,
        Some("tcp") => {
            port("fromPort").is_some_and(|from| from <= 22)
                && port("toPort").is_some_and(|to| to >= 22)
        }
        _ => false,
    }
}

/// Each refusal once, because one login that has run out refuses every question.
fn each_once(all: Vec<Refused>) -> Vec<Failure> {
    let mut each: Vec<Failure> = Vec::new();
    for failure in all.into_iter().map(nothing_started) {
        if !each.contains(&failure) {
            each.push(failure);
        }
    }
    each
}

/// A question before the start that got no answer leaves no server behind.
fn nothing_started(refused: Refused) -> Failure {
    let mut failure = refused.failure;
    if failure.may_have_happened() {
        failure.kind = FailureKind::Unreachable;
        failure.fix = Some("Nothing was started. Try again in a few minutes".to_owned());
    }
    failure
}
