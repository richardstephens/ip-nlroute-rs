use clap::{Args, Subcommand};
use ip_nlroute::NetlinkRouteHandle;
use ip_nlroute::link::LinkGetRequest;
use ip_nlroute::route::delete::RouteDeleteRequest;
use ip_nlroute::route::get::RouteGetRequest;
use std::net::Ipv4Addr;

#[derive(Args, Debug)]
pub struct RouteArgs {
    #[clap(subcommand)]
    sc: Option<RouteSubcommand>,
}

#[derive(Subcommand, Debug)]
pub enum RouteSubcommand {
    Show,
    DelDefault(RouteDelDefaultArgs),
}

pub fn route_main(args: RouteArgs) -> anyhow::Result<()> {
    match args.sc {
        None | Some(RouteSubcommand::Show) => route_show(),
        Some(RouteSubcommand::DelDefault(args)) => route_del_default(args),
    }
}

fn route_show() -> anyhow::Result<()> {
    let mut nl = NetlinkRouteHandle::open()?;
    let req = RouteGetRequest::new();
    let response = req.send(&mut nl)?;

    println!("{:#?}", response.routes);

    Ok(())
}

/// Delete matching default routes that egress through an interface.
#[derive(Args, Debug)]
pub struct RouteDelDefaultArgs {
    #[clap(long)]
    ifname: String,
    /// Match only routes using this gateway.
    #[clap(long)]
    gateway: Option<Ipv4Addr>,
    /// Match only routes with this metric (0 matches routes with no explicit metric).
    #[clap(long)]
    metric: Option<u32>,
}

fn route_del_default(del_args: RouteDelDefaultArgs) -> anyhow::Result<()> {
    let mut nl = NetlinkRouteHandle::open()?;
    let if_index = LinkGetRequest::for_ifname(&del_args.ifname)?
        .send(&mut nl)?
        .get_only()?
        .if_index;
    let response = RouteGetRequest::new().send(&mut nl)?;

    let matching = response.routes.iter().filter(|route| {
        route.dst_prefix_len == 0
            && route.oif == Some(if_index)
            && del_args.gateway.is_none_or(|g| route.gateway == Some(g))
            && del_args
                .metric
                .is_none_or(|m| route.metric.unwrap_or(0) == m)
    });
    for route in matching {
        RouteDeleteRequest::for_route(route)?.send(&mut nl)?;
        println!("deleted {:#?}", route);
    }

    Ok(())
}
